// This app negotiates one send-only Opus stream. Preserve the browser's
// payload type, ICE credentials and any unrelated format parameters.
function stereoAnswer(sdp){
 const pt=/^a=rtpmap:(\d+) opus\/48000\/2\s*$/im.exec(sdp)?.[1];
 if(!pt)return sdp;
 const fmt=new RegExp('^a=fmtp:'+pt+' ([^\\r\\n]*)','im');
 if(!fmt.test(sdp)){
  return sdp.replace(new RegExp('^a=rtpmap:'+pt+' [^\\r\\n]*','im'),'$&\r\na=fmtp:'+pt+' stereo=1')
 }
 return sdp.replace(fmt,(_,params)=>{
  const rest=params.split(';').filter(p=>p.trim() && !/^\s*stereo\s*=/i.test(p));
  return 'a=fmtp:'+pt+' '+[...rest,'stereo=1'].join(';')
 });
}

const rtcFrameMs=10;
function requestBuffer(health,ms){
 const receiver=health.receiver;
 try{
  if(receiver && 'jitterBufferTarget' in receiver){
   receiver.jitterBufferTarget=ms;
   health.requested=ms;
   return
  }
 }catch{}
 // Unsupported or rejected. Leave playback under browser control.
 health.requested=null;
}
function tuneBuffer(health,m){
 if(health.requested==null || !m.received)return;
 const current=health.requested;
 // The request is a hint. Avoid adding a second safety margin when the
 // receiver is already targeting at least one more frame on its own.
 const next=Math.min(40,current+rtcFrameMs);
 const covered=(m.minimum_buffer_ms??0)>=next || (m.target_buffer_ms??0)>=current+rtcFrameMs;
 const concealed=(m.concealed??0)-(m.silent_concealed??0);
 const unstable=m.lost>0 || m.discarded_packets>0 || concealed>=480 || m.jitter_ms>Math.max(10,current);
 if(unstable && !covered){
  health.stable=0;
  if(current<next)requestBuffer(health,next);
 }else if(current>rtcFrameMs && ++health.stable>=2){
  health.stable=0;
  requestBuffer(health,current-rtcFrameMs);
 }
}
// A receiver can raise its own target above a second after an outage. A
// backlog that large is audible even when it matches the browser's target.
const lateAudioMs=250;
function needsResync(health,m){
 const behind=m?.received>0 && m.buffer_ms>=lateAudioMs;
 health.backlog=behind?(health.backlog||0)+1:0;
 return behind && (m.buffer_ms>=500 || health.backlog>=2 || health.quiet) && !m.page_hidden &&
  (m.media_rtt_ms==null || m.media_rtt_ms<100) && (m.jitter_ms==null || m.jitter_ms<20);
}
// The existing visualiser goes flat shortly after desktop audio stops.
// Silence alone never cuts off sound. Check the actual delay once per
// transition without moving the two-second reporting baseline.
const quietSpectrum='viz:'+'!'.repeat(40);
function checkQuiet(peer,health,frame,resync){
 const wasQuiet=health.quiet;
 health.quiet=frame===quietSpectrum;
 if(!health.quiet || wasQuiet!==false || document.hidden || audio.paused ||
    peer.connectionState!=='connected' || !peer.getStats || health.checkingQuiet)return;
 const last=health.previous,now=performance.now();
 if(!last || now-(health.lastCheck??-Infinity)<750)return;
 health.lastCheck=now;
 return measureQuietDelay(peer,health,last,now,resync);
}
async function measureQuietDelay(peer,health,last,now,resync){
 health.checkingQuiet=true;
 try{
  const data=await peer.getStats();
  if(peer!==pc || peer.connectionState!=='connected' || !health.quiet ||
     audio.paused || document.hidden || performance.now()-now>500)return;
  const r=data.get(last.r.id);
  if(!r)return;
  const interval=rtcInterval(r,last.r,performance.now()-last.now);
  if(interval?.received>0 && interval.buffer_ms>=lateAudioMs)resync();
 }catch{
  // Missing receiver statistics leave the regular playback checks in charge.
 }finally{health.checkingQuiet=false}
}
function rtcPath(data){
 let selected,backup;
 data.forEach(r=>{
  if(r.type==='transport' && r.selectedCandidatePairId)selected=data.get?.(r.selectedCandidatePairId);
  if(r.type==='candidate-pair' && r.state==='succeeded' && r.nominated)backup=r;
 });
 const pair=selected||backup;
 const protocol=pair && data.get?.(pair.localCandidateId)?.protocol;
 return {media_rtt_ms:rtcMs(pair?.currentRoundTripTime),
  protocol:protocol==='udp'||protocol==='tcp'?protocol:null};
}
function rtcMs(seconds){
 return Number.isFinite(seconds) && seconds>=0?Math.round(seconds*1000):null
}
// All receive counters are cumulative. The same interval drives the phone
// readout and buffer hints whether or not the user shares measurements.
function rtcInterval(r,prev,elapsed){
 if(!prev || prev.id!==r.id || r.packetsReceived<prev.packetsReceived || elapsed<=0)return null;
 const delta=key=>Number.isFinite(r[key]) && Number.isFinite(prev[key]) && r[key]>=prev[key]?
  r[key]-prev[key]:null;
 const received=delta('packetsReceived');
 const lost=Number.isFinite(r.packetsLost) && Number.isFinite(prev.packetsLost)?
  r.packetsLost-prev.packetsLost:null; // Late packets can reduce the loss count.
 const missing=Math.max(0,lost);
 const emitted=delta('jitterBufferEmittedCount');
 const average=key=>emitted>0 && delta(key)!=null?rtcMs(delta(key)/emitted):null;
 const bytes=delta('bytesReceived');
 return {received,lost,loss_ppm:lost!=null && received+missing>0?Math.round(1e6*missing/(received+missing)):null,
  kbps:bytes==null?null:Math.round(bytes*8/elapsed),concealed:delta('concealedSamples'),
  silent_concealed:delta('silentConcealedSamples'),discarded_packets:delta('packetsDiscarded'),
  concealment_events:delta('concealmentEvents'),buffer_ms:average('jitterBufferDelay'),
  minimum_buffer_ms:average('jitterBufferMinimumDelay'),
  target_buffer_ms:average('jitterBufferTargetDelay')};
}
function rtcReport(r,m){
 const show=(v,unit='')=>v==null?'unavailable':v+unit;
 return [
  'Received '+r.packetsReceived+' packets · Lost '+show(r.packetsLost),
  'Recent loss '+(m.loss_ppm==null?'unavailable':(m.loss_ppm/10000).toFixed(2)+'%')+' · Audio '+show(m.kbps,' kbps'),
  'Media RTT '+show(m.media_rtt_ms,' ms')+(m.protocol?' ('+m.protocol.toUpperCase()+')':'')+' · Jitter '+show(m.jitter_ms,' ms'),
  'Buffer delay '+show(m.buffer_ms,' ms')+' · Browser target '+show(m.target_buffer_ms,' ms'),
  'Minimum '+show(m.minimum_buffer_ms,' ms')+' · Requested '+(m.requested_buffer_ms==null?'browser managed':m.requested_buffer_ms+' ms'),
  'Recent concealed samples '+show(m.concealed)+' · Events '+show(m.concealment_events),
  'Discarded packets '+show(m.discarded_packets)+' · Timer delay '+show(m.timer_late_ms,' ms')
 ].join('\n');
}
