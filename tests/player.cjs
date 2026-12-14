const fs=require('node:fs'),vm=require('node:vm'),assert=require('node:assert/strict');
const { page, read } = require('./player-source.cjs');
const html = page();
const js = html.split('<script>')[1].split('</script>')[0];
let socket,peer,beat,probe,draw,startTimes=[],clock=0,chartHeight=0,packets=0;
const nodes={},timers=new Map(),listeners={};
const brush={createLinearGradient(){return {addColorStop(){}}},clearRect(){},beginPath(){},moveTo(){},lineTo(x,y){chartHeight=Math.max(chartHeight,y-150)},stroke(){}};
function get(name){
 return nodes[name]??={dataset:{},setAttribute(k,v){this[k]=v},showModal(){this.open=true},close(){this.open=false},focus(){},classList:{toggle(){}},getContext:()=>brush,click(){this.onclick()}};
}
for(const id of ['transport','codec','buffer','opus']){
 const options=html.split('<select id="'+id+'">')[1].split('</select>')[0];
 const select=get('#'+id);
 select.parentElement={};
 select.value=(options.match(/value="([^"]+)" selected/)||options.match(/value="([^"]+)"/))[1];
 Object.defineProperty(select,'selectedOptions',{get(){
   return [{textContent:options.split('value="'+this.value+'"')[1].split('>')[1].split('<')[0]}]
 }});
}
get('#guidance').textContent=html.match(/id="guidance"[^>]*>([^<]+)/)[1];
get('#status').dataset.computer='Studio-PC';
let fetchMode='fail',finishLoad,playedFrames=0,bufferSeconds=.03;
const rx={packetsLost:0,silentConcealedSamples:0,packetsDiscarded:0,concealedSamples:0,concealmentEvents:0,jitter:0.006};
get('audio').play=async()=>{};
const context={
 MediaStream:class {},
 async fetch(url){
   assert.equal(url,'opus.wasm?v=1');
   if(fetchMode==='fail')throw Error('unavailable');
   if(fetchMode==='wait')await new Promise(done=>{finishLoad=done});
   return {ok:true,arrayBuffer:async()=>Uint8Array.from(read('assets/opus.wasm')).buffer}
 },
 document:{querySelector:get,hidden:false,addEventListener(name,fn){listeners[name]=fn}},location:{host:'localhost:8090',pathname:'/mock/'},
 window:{AudioContext:class {
   state='running';get currentTime(){return clock} resume(){} close(){}
   createBuffer(c,n,hz){return {getChannelData:()=>new Float32Array(n),duration:n/hz}}
   createBufferSource(){return {connect(){},stop(){},start(t,offset,duration){startTimes.push(t);playedFrames+=Math.round(48000*(duration??this.buffer.duration))}}}
 }},navigator:{audioSession:{type:'auto'}},performance:{now:()=>clock*1000+2000},
 WebSocket:class {
   constructor(url,protocol){assert.equal(url,'ws://localhost:8090/mock-stream');assert.equal(protocol,'anyspeaker-v3');socket=this}
   messages=[];readyState=1;send(m){this.message=m;this.messages.push(m)} close(){this.readyState=3}
 },
 RTCPeerConnection:class {
   constructor(){peer=this}
   change(state){this.connectionState=state;this.onconnectionstatechange()}
   close(){this.closed=true}
   iceGatheringState='complete';
   async setRemoteDescription(){}
   async createAnswer(){return {type:'answer',sdp:'v=0\r\na=rtpmap:96 opus/48000/2\r\na=fmtp:96 minptime=10;stereo=0;useinbandfec=1\r\n'}}
   async setLocalDescription(answer){this.localDescription=answer}
   async getStats(){return new Map([
     ['audio',{id:'audio',type:'inbound-rtp',kind:'audio',packetsReceived:packets,...rx,bytesReceived:packets*320,
      jitterBufferMinimumDelay:packets*480*.014,jitterBufferDelay:packets*480*bufferSeconds,jitterBufferEmittedCount:packets*480,jitterBufferTargetDelay:packets*480*.022}],
     ['control',{type:'transport',selectedCandidatePairId:'pair'}],
     ['pair',{type:'candidate-pair',currentRoundTripTime:.007,localCandidateId:'local'}],
     ['local',{protocol:'udp',address:'private-ip'}]
   ])}
 },
 requestAnimationFrame(fn){draw=fn},setInterval(fn,ms){if(ms===2000)beat=fn;else if(ms===100)probe=fn},clearInterval(){},
 setTimeout(fn,ms){timers.set(fn,ms);return fn},clearTimeout(fn){timers.delete(fn)}
};
vm.runInNewContext(js,context);
function runTimer(ms){
 const fn=[...timers].find(t=>t[1]===ms)?.[0];
 assert(fn,'missing '+ms+'ms timer');
 timers.delete(fn);fn();
}
async function heartbeat(){
 beat();assert.match(socket.message,/^ping:\d+$/);
 await socket.onmessage({data:socket.message.replace('ping:','pong:')});
}
function consent(enabled){
 const toggle=get('#share');
 toggle.checked=enabled;
 toggle.onchange();
}
function reports(){
 return socket.messages.filter(m=>m.startsWith('diag:{')).map(m=>JSON.parse(m.slice(5)));
}
async function test(){
 assert.equal(get('#share').checked,false);
 const stats=get('#stats'),showStats=get('#showStats');
 assert(!showStats.checked && stats.hidden);
 assert(get('#auto').checked);
 get('#settings').click();
 assert(get('#options').open);
 get('#done').click();
 assert(!get('#options').open);
 assert.equal(get('#buffer').value,'48');
 assert.equal(get('#codec').value,'music');
 assert.equal(get('#eq').checked,false);
 assert.equal(get('#transport').value,'rtc');
 assert(get('#buffer').parentElement.hidden);
 const late=context.rtcInterval({packetsReceived:20,packetsLost:0},{packetsReceived:10,packetsLost:1},100);
 assert.equal(late.lost,-1);
 assert.equal(late.loss_ppm,0);
 assert.equal(late.buffer_ms,null);
 assert.equal(context.rtcInterval({packetsReceived:1},{packetsReceived:10},100),null);
 const hints={receiver:{jitterBufferTarget:10},requested:10,stable:0};
 context.tuneBuffer(hints,{received:200,concealed:1200,silent_concealed:1200,jitter_ms:1});
 assert.equal(hints.requested,10);
 const syncCheck={},lag={received:300,target_buffer_ms:80,buffer_ms:814,jitter_ms:1,media_rtt_ms:183};
 assert(!context.needsResync(syncCheck,lag));
 assert(!context.needsResync(syncCheck,lag)); // connection still struggling
 assert(!context.needsResync(syncCheck,{...lag,buffer_ms:1425,media_rtt_ms:6,page_hidden:true}));
 assert(context.needsResync(syncCheck,{...lag,buffer_ms:1100,media_rtt_ms:12}));
 assert(!context.needsResync(syncCheck,{...lag,buffer_ms:90,media_rtt_ms:6}));
 assert(context.needsResync(syncCheck,{...lag,buffer_ms:1392,target_buffer_ms:1400,media_rtt_ms:6}));
 const moderate={...lag,buffer_ms:300,target_buffer_ms:300,media_rtt_ms:6},h={};
 assert(!context.needsResync(h,moderate));
 assert(context.needsResync(h,moderate));
 assert(!context.needsResync(h,{...moderate,received:0}));
 assert(!context.needsResync({quiet:true},{...moderate,buffer_ms:135}));
 context.tuneBuffer(hints,{received:200,concealed:1500,target_buffer_ms:80});
 assert.equal(hints.requested,10);
 context.tuneBuffer(hints,{received:200,discarded_packets:2,minimum_buffer_ms:80});
 assert.equal(hints.requested,10);
 context.tuneBuffer(hints,{received:200,discarded_packets:2});
 assert.equal(hints.requested,20);
 for(let i=0;i<5;i++)context.tuneBuffer(hints,{received:200,jitter_ms:47});
 assert.equal(hints.receiver.jitterBufferTarget,40);
 for(let i=0;i<6;i++)context.tuneBuffer(hints,{received:200,jitter_ms:2});
 assert.equal(hints.requested,10);
 const session=context.navigator.audioSession;
 assert.equal(session.type,'auto');
 get('#toggle').click();
 assert.equal(session.type,'playback'); // Requested during the tap, before signalling.
 await socket.onopen();
 assert.equal(socket.message,'rtc256');
 peer.change('connected');
 assert.equal(get('#status').textContent,'Playing from Studio-PC');
 assert(get('#presetHint').hidden && !get('#presets').disabled && !get('#transport').disabled);
 clock+=2;await heartbeat();
 assert(stats.hidden && stats.textContent.includes('WebRTC'));
 const live=socket;
 showStats.checked=true;showStats.onchange();
 assert(!stats.hidden && !get('#share').checked);
 showStats.checked=false;showStats.onchange();
 assert(stats.hidden && socket===live && !socket.messages.includes('diag:on'));
 const audio=get('audio');
 audio.controls=audio.paused=true;audio.onpause();
 assert.equal(get('#status').textContent,'Use the audio control to play');
 audio.paused=false;audio.onplaying();
 assert.equal(get('#status').textContent,'Playing from Studio-PC');
 await socket.onmessage({data:'v=0\r\n'});
 assert.equal(socket.message,'v=0\r\na=rtpmap:96 opus/48000/2\r\na=fmtp:96 minptime=10;useinbandfec=1;stereo=1\r\n');
 assert.equal(context.stereoAnswer('v=0\r\na=rtpmap:111 OPUS/48000/2\r\n'),'v=0\r\na=rtpmap:111 OPUS/48000/2\r\na=fmtp:111 stereo=1\r\n');
 session.type='auto';
 get('#toggle').click();
 assert.equal(session.type,'auto');
 assert.equal(get('#status').textContent,'Stopped');
 assert(!get('#presetHint').hidden && !stats.textContent);
 get('#transport').value='adaptive';get('#transport').onchange();
 const guidance=get('#guidance');
 assert.match(guidance.textContent,/foreground/);
 get('#toggle').click();await socket.onopen();
 assert.equal(session.type,'playback');
 delete context.navigator.audioSession;
 assert.equal(socket.message,'video:ima');
 assert.equal(get('#musicNote').hidden,false);
 const block=new ArrayBuffer(24+512),header=new DataView(block);
 for(let i=0;i<150;i++){
   clock=i*505/48000;
   header.setUint32(0,Math.round(clock*1000),true);
   header.setUint32(8,i,true);
   header.setInt16(24,i<40?500:0,true);
   await socket.onmessage({data:block});
   if(i===30)assert.equal(get('#status').textContent,'Playing from Studio-PC');
 }
 assert.equal(get('#status').textContent,'Connected · Studio-PC is sending silence');
 socket.onclose({code:1006});
 runTimer(1500);socket.onopen();assert.equal(socket.message,'resume:video:ima');
 socket.onclose({code:4001});assert.equal(timers.size,0);
 fetchMode='wait';
 get('#codec').value='music';
 get('#toggle').click();
 const cancelled=socket,loading=socket.onopen();
 get('#toggle').click();finishLoad();await loading;
 assert.equal(cancelled.messages.length,0);
 fetchMode='ok';
 const choose=id=>{const radio=get('#'+id);radio.checked=true;radio.onchange()};
 for(const [id,format,delay,wire] of [
   ['video','music','48','video:music'],['music','flac','125','flac'],['smooth','music','190','music']
 ]){
   choose(id);
   assert.equal(get('#transport').value,'adaptive');
   assert.equal(get('#codec').value,format);
   assert.equal(get('#buffer').value,delay);
   assert(!get('#auto').checked && get('#'+id).checked);
   get('#toggle').click();await socket.onopen();
   assert.equal(socket.message,wire);
   assert(!get('#presets').disabled && get('#presetHint').hidden);
   get('#settings').click();get('#done').click();
   assert.equal(socket.readyState,1);
   get('#toggle').click();
   assert(!get('#presets').disabled);
 }
 get('#buffer').value='65';get('#buffer').onchange();
 assert.match(get('#presetHint').textContent,/Custom/);
 assert(!get('#smooth').checked);
 choose('auto');
 assert.equal(get('#transport').value,'rtc');
 choose('video');
 get('#eq').checked=true;
 get('#toggle').click();await socket.onopen();
 assert.equal(socket.message,'eq:video:music');
 socket.onclose({code:1006});runTimer(1500);await socket.onopen();
 assert.equal(socket.message,'resume:eq:video:music');
 get('#eq').checked=false;get('#eq').onchange();
 assert.equal(socket.readyState,3);
 runTimer(400);await socket.onopen();
 assert.equal(socket.message,'resume:video:music');
 consent(true);
 choose('music');choose('smooth');
 context.navigator.audioSession={type:'auto'};
 choose('auto');
 assert.equal(context.navigator.audioSession.type,'playback');
 delete context.navigator.audioSession;
 assert.equal(get('#toggle').textContent,'Cancel');
 assert.equal(timers.size,1);
 runTimer(400);await socket.onopen();
 assert.deepEqual(socket.messages,['resume:rtc256','diag:on']);
 peer.change('connected');
 assert.equal(get('#status').textContent,'Playing from Studio-PC');
 assert(get('#presetHint').hidden && stats.hidden);
 consent(false);
 get('#opus').value='rtc320';get('#opus').onchange();
 runTimer(400);await socket.onopen();
 assert.equal(socket.message,'resume:rtc320');
 get('#transport').value='adaptive';get('#transport').onchange();
 get('#codec').value='pcm';get('#codec').onchange();
 get('#buffer').value='125';get('#buffer').onchange();
 runTimer(400);await socket.onopen();
 assert.equal(socket.message,'resume:pcm');
 socket.onclose({code:4001});
 assert.equal(timers.size,0);
 choose('video');
 assert.equal(get('#toggle').textContent,'Play');
 get('#toggle').click();await socket.onopen();
 choose('music');get('#toggle').click();
 assert.equal(timers.size,0);
 assert.equal(get('#toggle').textContent,'Play');
 choose('video');
 console.log('Live preset changes, playback settings, private stats, Cancel and desktop Stop passed');
 for(const mode of ['music','ima','pcm24','flac','pcm']){
   clock=0;startTimes=[];playedFrames=0;
   get('#codec').value=mode;get('#toggle').click();await socket.onopen();
   assert.equal(socket.message,'video:'+mode);
   const silence=Buffer.from('fff8aa1800ba00000000000060aa','hex');
   const [n,size]={music:[480,240],ima:[505,512],pcm:[256,1024],pcm24:[256,1536],flac:[1024,silence.length]}[mode];
   const data=new ArrayBuffer(24+size),header=new DataView(data);
   if(mode==='flac')new Uint8Array(data,24).set(silence);
   if(mode==='music')new Uint8Array(data,24).set([0xf4,0xff,0xfe]);
   for(let i=0;i<600;i++){
     clock=i*n/48000;
     if(i===120){await heartbeat();assert.equal(reports().length,0);consent(true)}
     if(i===360)await heartbeat();
     header.setUint32(0,Math.round(clock*1000),true);
     header.setUint32(4,1,true);
     header.setUint32(8,i,true);
     header.setUint32(12,55,true);
     header.setUint32(20,15,true);
     await socket.onmessage({data});
   }
   await heartbeat();
   assert(Math.abs(playedFrames-600*n)<600);
   assert.match(get('#report').textContent,/Estimated PC to Web Audio [4-6]\d ms/);
   const [shared]=reports();
   assert.equal(shared.metrics.preset_ms,48);
   assert.equal(shared.metrics.capture_age_ms,15);
   assert.equal(shared.metrics.underruns,0);
   assert.equal(shared.metrics.discarded_ms,0);
   if(mode==='ima')assert(socket.messages.includes('ack:4'));
   if(mode==='music'){
     if(process.argv[2]==='--fixture')fs.writeFileSync(process.argv[3],JSON.stringify(shared));
     header.setUint32(12,200,true);
     for(let seq=600;seq<618;seq++){
       header.setUint32(8,seq,true);
       await socket.onmessage({data});
     }
     assert(socket.messages.some(m=>/^ack:61[5-7]$/.test(m)),'flush ACKs during a throttled burst');
     const count=socket.messages.length;
     await socket.onmessage({data:'ack?'});
     assert.equal(socket.messages.length,count+1);
     assert.equal(socket.message,'ack:617');
     header.setUint32(8,670,true);
     header.setUint32(16,4800,true);
     await socket.onmessage({data});
     assert.equal(socket.readyState,1);
   }
   consent(false);get('#toggle').click();
 }
 console.log('Video sync default, retry, short packets, ACKs, all audio formats and timing passed');
 get('#buffer').value='190';get('#buffer').onchange();
 assert(get('#videoNote').hidden);
 get('#codec').value='ima';clock=0;
 get('#toggle').click();socket.onopen();
 const frame=new ArrayBuffer(1044),stamp=new DataView(frame);
 const send=async i=>{
   stamp.setUint32(0,Math.floor(i*1017/48),true);
   stamp.setUint32(8,i,true);
   await socket.onmessage({data:frame});
 };
 consent(true);
 for(let i=0;i<120;i++){
   clock=i*1017/48000;
   if(i===48 || i===96)probe();
   if(i===48)assert.doesNotMatch(guidance.textContent,/running late/);
   await send(i);
 }
 assert.match(guidance.textContent,/running late/);
 context.document.hidden=true;listeners.visibilitychange();
 clock+=.1;probe();
 clock+=.525;await send(120);
 context.document.hidden=false;listeners.visibilitychange();
 await heartbeat();
 const m=reports()[0].metrics;
 assert.equal(m.preset_ms,190);
 assert.equal(m.late_timer_ticks,3);
 assert(m.page_hidden && m.latest_underrun.page_hidden && m.latest_underrun.slow_timers);
 assert.equal(m.latest_underrun.timer_ticks,1);
 assert.equal(m.latest_underrun.arrival_ms,625);
 assert(m.latest_underrun.prior_scheduled_ms>0);
 assert(m.latest_underrun.prior_scheduled_ms<=m.latest_underrun.prior_queue_ms);
 assert.match(get('#report').textContent,/Hidden · Timer ticks 1/);
 consent(false);
 for(let i=0;i<55;i++){clock+=.1;probe()}
 assert.doesNotMatch(guidance.textContent,/running late/);
 consent(true);clock+=.1;probe();await heartbeat();
 assert.equal(reports()[1].metrics.page_hidden,false);
 assert.equal(reports()[1].metrics.late_timer_ticks,0);
 assert.equal(reports()[1].metrics.latest_underrun,null);
 consent(false);get('#toggle').click();
 console.log('Smooth, foreground advice, delayed probes and visibility reports passed');
 get('#buffer').value='125';
 for(const mode of ['ima','pcm24','flac','pcm']){
   clock=0;startTimes=[];
   get('#codec').value=mode;get('#toggle').click();socket.onopen();assert.equal(socket.message,mode);
   assert.equal(get('#toggle').textContent,'Cancel');
   await socket.onmessage({data:'viz:'+'{'.repeat(40)});draw(2010);assert(chartHeight>60);
   // A complete libFLAC frame of silence, with a valid CRC.
   const silence=Buffer.from('fff8aa1800ba00000000000060aa','hex');
   const [n,size]={ima:[1017,1024],pcm:[480,1920],pcm24:[480,2880],flac:[1024,silence.length]}[mode];
   const data=new ArrayBuffer(20+size),header=new DataView(data);
   if(mode==='flac')new Uint8Array(data,20).set(silence);
   let seq=0;
   const packet=async (t,d)=>{
     clock=Math.max(clock,t+d);
     header.setUint32(0,Math.round(1000*t),true);
     header.setUint32(4,3,true);
     header.setUint32(8,seq++,true);
     header.setUint32(12,85,true);
     await socket.onmessage({data});
   };
   for(let i=0;i<600;i++){
     if(i%90===89)await heartbeat();
     await packet(i*n/48000,i%100===55?.085:0);
     if(i===0)assert.equal(get('#toggle').textContent,'Stop');
   }
   assert(Math.abs(startTimes.length*1024-600*n)<1200);
   for(let i=1;i<startTimes.length;i++)assert(Math.abs(startTimes[i]-startTimes[i-1]-1024/48000)<1e-8);
   clock+=.09;probe();assert(socket.messages.includes('ack:599'));
   await heartbeat();assert.match(get('#stats').textContent,/0 gaps/);
   assert(socket.messages.includes('ack:0') && socket.messages.includes('ack:599'));
   assert(!socket.messages.some(m=>m.startsWith('diag:')));
   consent(true);
   assert.equal(socket.message,'diag:on');
   for(let i=600;i<695;i++)await packet(i*n/48000,i===600?.5:0);
   await heartbeat();assert.match(get('#stats').textContent,/1 gap/);
   const report=get('#report');
   assert.match(report.textContent,/Stale audio removed 0 ms/);
   assert.match(report.textContent,/Recent underruns[\s\S]*Dispatch 3 ms/);
   assert.match(report.textContent,/Timer delay [1-9]\d+ ms/);
   assert.match(report.textContent,/Unacknowledged audio 85 ms/);
   const [shared]=reports();
   assert.equal(shared.metrics.kind,'adaptive');
   assert.equal(shared.metrics.underruns,1);
   assert.equal(shared.metrics.latest_underrun.dispatch_ms,3);
   assert(shared.metrics.latest_underrun.arrival_ms>=500);
   assert.equal(shared.metrics.flight_ms,85);
   await socket.onmessage({data:'diag:saved'});
   assert.match(get('#shareStatus').textContent,/PC saved/);
   consent(false);assert.equal(socket.message,'diag:off');
   seq+=20;header.setUint32(16,4800,true);
   await packet(695*n/48000,0);await heartbeat();
   assert.match(report.textContent,/Skipped by PC 100 ms/);
   assert.match(report.textContent,/Queue resets 1/);
   beat();const oldReply=socket.message.replace('ping:','pong:');
   clock+=2;beat();clock+=.2;
   await socket.onmessage({data:oldReply});assert.match(get('#stats').textContent,/2200 ms RTT/);
   assert.equal(reports().length,1);
   consent(true);clock+=2;await heartbeat();
   assert.equal(reports().length,2);
   assert.equal(reports()[1].metrics.latest_underrun,null);
   assert.equal(reports()[1].metrics.skipped_ms,0);
   assert.equal(reports()[1].metrics.underruns,0);
   assert.equal(reports()[1].metrics.arrival_max_ms,0);
   consent(false);
   get('#toggle').click();assert.equal(socket.readyState,3);
   console.log(mode,'timed stream, matched RTT, ACKs, live recovery, diagnostics, visualiser and stop passed');
 }
 get('#toggle').click();socket.onopen();
 await socket.onmessage({data:new ArrayBuffer(10)});
 assert.match(get('#status').textContent,/Invalid audio data/);

 // A desktop stop must cancel playback even when only the close code arrives.
 get('#toggle').click();socket.onopen();
 socket.onclose({code:1006});
 runTimer(1500);socket.onopen();assert.equal(socket.message,'resume:pcm');
 socket.onclose({code:4001});
 assert.equal(timers.size,0);
 assert.equal(get('#toggle').textContent,'Play');
 assert.match(get('#status').textContent,/Stopped on PC/);
 get('#toggle').click();socket.onopen();assert.equal(socket.message,'pcm');
 await socket.onmessage({data:'stopped'});
 assert.equal(socket.readyState,3);
 assert.equal(timers.size,0);
 assert.equal(get('#toggle').textContent,'Play');

 get('#transport').value='rtc';get('#transport').onchange();
 assert(get('#codec').parentElement.hidden && !get('#opus').parentElement.hidden);
 assert.equal(get('#opus').value,'rtc256');
 for(const [mode,rate] of [['rtc','128'],['rtc320','320'],['rtc256','256']]){
   get('#opus').value=mode;
   get('#toggle').click();socket.onopen();assert.equal(socket.message,mode);
   assert.equal(get('#toggle').textContent,'Cancel');
   peer.change('connected');await heartbeat();
   assert.equal(get('#toggle').textContent,'Stop');
   assert.match(get('#stats').textContent,new RegExp('WebRTC · Opus · '+rate+' kbps target'));
   socket.onclose({code:1006});runTimer(1500);socket.onopen();
   assert.equal(socket.message,'resume:'+mode);
   get('#toggle').click();
 }
 get('#toggle').click();socket.onopen();
 await socket.onmessage({data:'stopped'});
 assert(peer.closed);assert.equal(timers.size,0);
 assert.equal(get('#toggle').textContent,'Play');
 console.log('Desktop stop, retry suppression and manual restart passed');
 get('#toggle').click();socket.onopen();assert.equal(socket.message,'rtc256');
 const receiver={jitterBufferTarget:null};
 peer.ontrack({track:{},receiver});
 assert.equal(receiver.jitterBufferTarget,10);
 peer.change('connected');packets=100;await heartbeat();
 assert.match(get('#report').textContent,/Media RTT 7 ms \(UDP\)/);
 assert.equal(reports().length,0);
 consent(true);clock+=2;packets+=8;await heartbeat();
 rx.packetsLost=2;rx.packetsDiscarded=1;rx.silentConcealedSamples=100;rx.concealedSamples=960;rx.concealmentEvents=1;
 clock+=2;packets+=198;await heartbeat();
 assert.equal(receiver.jitterBufferTarget,10);
 assert.match(get('#report').textContent,/Recent loss 1.00%/);
 assert.match(get('#report').textContent,/Buffer delay 30 ms/);
 assert.equal(reports().length,1);
 assert.equal(reports()[0].metrics.kind,'webrtc');
 assert.deepEqual(reports()[0].metrics,{kind:'webrtc',received:198,lost:2,loss_ppm:10000,
  kbps:253,concealed:960,concealment_events:1,jitter_ms:6,buffer_ms:30,target_buffer_ms:22,
  requested_buffer_ms:10,minimum_buffer_ms:14,silent_concealed:100,discarded_packets:1,
  timer_late_ms:0,page_hidden:false,media_rtt_ms:7,protocol:'udp'});
 assert(!JSON.stringify(reports()).includes('private-ip'));
 const originalStats=peer.getStats;
 let finish;
 peer.getStats=()=>new Promise(resolve=>{finish=resolve});
 clock+=2;beat();consent(false);
 finish(await originalStats());
 await new Promise(setImmediate);
 assert.equal(reports().length,1);
 peer.getStats=originalStats;
 for(let i=0;i<3;i++){clock+=2;packets+=200;await heartbeat()}
 assert.equal(receiver.jitterBufferTarget,10);
 assert.equal(reports().length,1);
 peer.change('disconnected');peer.change('connected');
 assert(![...timers.values()].includes(4000));
 for(let i=0;i<3;i++){clock+=2;await heartbeat()}
 assert(peer.closed);assert.equal(get('#toggle').textContent,'Cancel');
 consent(true);
 runTimer(1500);socket.onopen();assert.equal(socket.message,'diag:on');peer.change('connected');
 peer.change('disconnected');runTimer(4000);assert(peer.closed);
 runTimer(3000);socket.onopen();peer.change('failed');
 assert.equal(get('#transport').value,'adaptive');
 assert(!get('#codec').parentElement.hidden && get('#opus').parentElement.hidden);
 assert.equal(get('#toggle').textContent,'Cancel');
 runTimer(400);await socket.onopen();
 assert.deepEqual(socket.messages,['resume:pcm','diag:on']);
 socket.onclose({code:4001});
 assert.equal(get('#toggle').textContent,'Play');
 assert.equal(timers.size,0);
 consent(false);
 function startRTC(){
  get('#transport').value='rtc';get('#transport').onchange();
  get('#toggle').click();return socket.onopen();
 }
 const sound=()=>socket.onmessage({data:'viz:'+'{'.repeat(40)});
 const quiet=()=>socket.onmessage({data:'viz:'+'!'.repeat(40)});
 for(const delay of [.035,.135,.350]){
  bufferSeconds=delay;
  await startRTC();
  const before=peer;
  peer.change('connected');
  clock+=2;packets+=200;await heartbeat();
  await sound();
  clock+=.6;packets+=60;
  await quiet();
  assert.equal(peer!==before,delay>=.25);
  assert.equal(socket.messages.filter(m=>m==='resync').length,delay>=.25?1:0);
  assert.equal(reports().length,0);
  get('#toggle').click();
 }
 // A slow measurement must never restart a stopped stream.
 bufferSeconds=1;
 await startRTC();
 peer.change('connected');clock+=2;packets+=200;await heartbeat();
 await sound();clock+=.5;packets+=50;
 const snapshot=await peer.getStats();
 let resolveQuiet;
 peer.getStats=()=>new Promise(resolve=>{resolveQuiet=resolve});
 const pendingQuiet=quiet();
 get('#toggle').click();resolveQuiet(snapshot);await pendingQuiet;
 assert(!socket.messages.includes('resync'));
 assert.equal(timers.size,0);
 console.log('Pause checks preserve healthy audio, clear stale audio and respect Stop');
 await startRTC();
 const original=peer,control=socket;
 peer.change('connected');
 clock+=2;packets+=200;await heartbeat();
 assert.equal(peer,original);
 clock+=2;packets+=200;await heartbeat();
 assert(original.closed && peer!==original);
 assert.equal(socket,control);
 assert.equal(socket.message,'resync');
 await socket.onmessage({data:'v=0\r\n'});
 peer.change('connected');
 for(let i=0;i<4;i++){clock+=2;packets+=200;await heartbeat()}
 assert.equal(socket.messages.filter(m=>m==='resync').length,1);
 assert.equal(reports().length,0);
 for(let i=0;i<26;i++){clock+=2;packets+=200;await heartbeat()}
 assert.equal(socket.message,'resync');
 await socket.onmessage({data:'stopped'});
 assert(peer.closed && timers.size===0);
 bufferSeconds=.03;
 console.log('Large WebRTC backlog, media-only resync, cooldown, consent and PC Stop passed');
 // Simulate an audio session reset across lock, unlock and reconnect.
 let type='auto',requests=0;
 context.navigator.audioSession={
   get type(){return type},set type(value){type=value;requests++}
 };
 const hidePage=hidden=>{context.document.hidden=hidden;listeners.visibilitychange()};
 await startRTC();
 const lockedPeer=peer,lockedSocket=socket;
 peer.ontrack({track:{},receiver:{}});
 peer.change('connected');
 audio.paused=false;
 hidePage(true);
 assert.equal(requests,1); // No reconfiguration while playback mode is still set.
 for(let i=0;i<3;i++){clock+=2;packets+=200;await heartbeat()}
 type='auto';hidePage(false);
 assert.equal(type,'playback');
 type='auto';hidePage(true);
 assert.equal(type,'playback');
 assert.equal(peer,lockedPeer);
 assert.equal(socket,lockedSocket);
 assert(!peer.closed && !socket.messages.includes('resync'));
 audio.paused=true;type='auto';hidePage(false);
 assert.equal(type,'auto');
 audio.paused=false;
 socket.onclose({code:1006});runTimer(1500);
 assert.equal(type,'playback');
 await socket.onopen();
 type='auto';peer.ontrack({track:{},receiver:{}});
 assert.equal(type,'playback');
 get('#toggle').click();
 type='auto';hidePage(true);hidePage(false);
 assert.equal(type,'auto');
 assert.equal(timers.size,0);
 context.navigator.audioSession={set type(value){throw Error('session unavailable')}};
 await startRTC();
 peer.ontrack({track:{},receiver:{}});
 peer.change('connected');
 hidePage(true);hidePage(false);
 assert.equal(get('#status').textContent,'Playing from Studio-PC');
 get('#toggle').click();
 delete context.navigator.audioSession;
 console.log('Playback session on Play, lock, unlock and reconnect, with browser fallback passed');
 await startRTC();
 peer.ontrack({track:{},receiver:{}});
 peer.change('connected');await heartbeat();
 assert.match(get('#report').textContent,/browser managed/);
 clock+=3;packets+=300;await heartbeat();
 assert.match(get('#report').textContent,/Timer delay 1000 ms/);
 get('#toggle').click();
 await startRTC();
 peer.ontrack({track:{},receiver:{set jitterBufferTarget(v){throw Error('unsupported')}}});
 runTimer(8000);
 assert(peer.closed);
 get('#toggle').click();
 assert.equal(timers.size,0);
 await startRTC();
 await socket.onmessage({data:'Error: Another player is connected.'});
 assert.equal(timers.size,0);
 assert.equal(get('#transport').value,'rtc');
 await startRTC();
 peer.change('connected');packets=0;clock+=6;await heartbeat();
 assert(peer.closed);
 assert.equal(get('#transport').value,'adaptive');
 get('#toggle').click();
 assert.equal(timers.size,0);
 get('#codec').value='music';get('#eq').checked=true;get('#buffer').value='48';
 await startRTC();
 peer.setRemoteDescription=async()=>{throw Error('unavailable')};
 await socket.onmessage({data:'v=0'});
 runTimer(400);await socket.onopen();
 assert.equal(socket.message,'resume:eq:video:music');
 assert.equal(get('#transport').value,'adaptive');
 get('#toggle').click();
 context.RTCPeerConnection=undefined;
 await startRTC();
 assert.equal(socket.message,'eq:video:music');
 assert.equal(get('#transport').value,'adaptive');
 context.window.onpagehide();
 assert.equal(get('#share').checked,false);
 console.log('Diagnostics opt-in, opt-out, reconnect, fresh counters and async cancellation passed');
 console.log('WebRTC jitter buffer, stalled media, disconnect grace, retries and fallback passed');
}
test().catch(e=>{console.error(e);process.exitCode=1})
