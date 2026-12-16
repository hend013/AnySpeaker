// Only the two self-contained functions are copied into the Blob. The private
// address and compiled decoder are supplied separately when the stream starts.
function adaptiveWorkerSource() {
  return ["'use strict';", adaptiveCodecs, runAdaptiveWorker, 'runAdaptiveWorker();'].join('\n');
}

function runAdaptiveWorker() {
  const {MusicDecoder, decodePacket, acknowledge} = adaptiveCodecs();
  self.onmessage = ({data: {url, protocol, format, video, module}}) => {
    const state = {video, lastSeq: null};
    if (format === 'music') state.music = new MusicDecoder(module);
    const socket = new WebSocket(url, protocol);
    socket.binaryType = 'arraybuffer';

    // Keep ACKs independent of short UI stalls. If the page stops consuming
    // audio, withhold receipts so the PC's normal flow control limits the
    // backlog. The page returns credit in batches of roughly 40 ms.
    const limit = 48 * (video ? 120 : 240);
    let pending = 0;
    function receipt(force = false) {
      if (pending <= limit) acknowledge(socket, state, performance.now(), force);
    }
    const flush = setInterval(receipt, 100);
    socket.onopen = () => self.postMessage({open: true});
    socket.onclose = ({code}) => {
      clearInterval(flush);
      self.postMessage({closed: code});
    };
    socket.onmessage = ({data}) => {
      if (data === 'ack?') return receipt(true);
      if (typeof data === 'string') return self.postMessage(data);
      let packet;
      try {
        packet = decodePacket(data, format, state);
      } catch {
        socket.onmessage = null;
        self.postMessage({invalid: true});
        return;
      }
      const frames = packet.samples.length / 2;
      // Only raw PCM already owns its input buffer. Never detach a reusable
      // decoder view (in particular, the WebAssembly instance's memory).
      if (packet.samples.buffer !== data) packet.samples = packet.samples.slice();
      // Workers and pages have different time origins. This timestamp is
      // used only for local diagnostics, never for scheduling playback.
      packet.decodedAt = performance.timeOrigin + performance.now();
      self.postMessage(packet, [packet.samples.buffer]);
      pending += frames;
      state.lastSeq = packet.seq;
      state.inFlight = packet.flightMs;
      receipt();
    };
    self.onmessage = ({data}) => {
      if (typeof data !== 'string') {
        const blocked = pending > limit;
        pending -= data.consumed;
        if (blocked && pending <= limit) receipt(true);
        return;
      }
      if (socket.readyState !== 1) return;
      if (data.startsWith('diag:{') && socket.bufferedAmount > 4096) return;
      if (data.startsWith('ping:')) receipt(true);
      socket.send(data);
    };
  };
}

let workerEnabled = typeof Worker === 'function';

// Adapt just the playback WebSocket API used by the page. The pairing and
// WebRTC sockets always stay on the page. Each stream owns one worker.
function workerSocket(url, protocol, format, video) {
  const source = new Blob([adaptiveWorkerSource()], {type: 'text/javascript'});
  const script = URL.createObjectURL(source);
  let worker;
  try {
    worker = new Worker(script);
  } finally {
    URL.revokeObjectURL(script);
  }
  let direct, consumed = 0;
  const socket = {
    worker, readyState: 0,
    get bufferedAmount() { return direct?.bufferedAmount ?? 0; },
    send(text) {
      if (direct) direct.send(text);
      else worker.postMessage(text);
    },
    close() {
      socket.readyState = 3;
      clearTimeout(startup);
      worker.terminate();
      direct?.close();
    }
  };
  function closed(code) {
    if (socket.readyState === 3) return;
    socket.close();
    socket.onclose?.({code});
  }
  function opened() {
    if (socket.readyState !== 0) return;
    clearTimeout(startup);
    socket.readyState = 1;
    socket.onopen?.();
  }
  function failed() {
    if (socket.readyState === 3 || direct) return;
    workerEnabled = false;
    // After listen, reuse the normal reconnect path and desktop Stop barrier.
    if (socket.readyState === 1) return closed(1006);
    // Startup failed before listen. Keep the original Play gesture and request.
    clearTimeout(startup);
    worker.terminate();
    socket.worker = null;
    try {
      direct = new WebSocket(url, protocol);
      direct.binaryType = 'arraybuffer';
      direct.onopen = opened;
      direct.onmessage = event => socket.onmessage?.(event);
      direct.onclose = event => closed(event.code);
    } catch {
      closed(1006);
    }
  }
  const startup = setTimeout(failed, 2000);
  worker.onerror = worker.onmessageerror = failed;
  worker.onmessage = event => {
    if (direct || socket.readyState === 3) return;
    const data = event.data;
    if (data.open) return opened();
    if (data.closed === 1006 && socket.readyState === 0) return failed();
    if (data.closed !== undefined) return closed(data.closed);
    if (data.invalid) return stop('Invalid audio data. Rescan the QR code.');
    socket.onmessage?.(event);
    if (data.samples && socket.readyState === 1) {
      consumed += data.samples.length / 2;
      if (consumed >= 48 * 40) {
        worker.postMessage({consumed});
        consumed = 0;
      }
    }
  };
  async function start() {
    let module;
    if (format === 'music') {
      try {
        module = await pageCodecs.loadMusicModule();
      } catch {
        format = 'ima';
      }
    }
    if (direct || socket.readyState === 3) return;
    socket.format = format;
    worker.postMessage({url, protocol, video, format, module});
  }
  start().catch(failed);
  return socket;
}
