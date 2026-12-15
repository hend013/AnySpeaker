// Deterministic dual-clock simulation, including work done within a contiguous audio source.
const assert = require('node:assert/strict');
const { Playout } = require('./player-source.cjs');
function run({name,duration=44,period=4,stall=0,drift=0,profile=125,n=1017,hz=48000,freezeAt=0,pauseAt=0,sourcePause=0,workerStall=false,repeatPause=false,once=false,arrivals={},timerMs=0,delayStep=0}){
 let end=0,holes=0,overlap=0,played=0,span=n/48000,high=0,alive=[],before=0;
 let allocations=0;
 const ctx={currentTime:0,state:'running',sampleRate:hz,
   createBuffer(c,size){
     allocations++;
     const buf=[new Float32Array(size),new Float32Array(size)];
     return {getChannelData:i=>buf[i]}
   },
   createBufferSource(){return {connect(){},stop(){this.stopped=true},start(t,offset,duration){
     assert(!alive.some(other=>other.buffer===this.buffer),'cannot overwrite a scheduled buffer');
     if(t+1e-6<end)overlap++;
     if(end&&t>end+1e-6)holes++;
     end=t+(duration??this.buffer.getChannelData(0).length/hz);played++;this.end=end;alive.push(this);
     assert(t+1e-9>=ctx.currentTime);
   }}}};
 const p=new Playout(ctx,profile),input=new Int16Array(n*2);
 // Map a moment in the stream to an interval between phone callbacks.
 const delays=new Map(Object.entries(arrivals).map(([at,ms])=>[Math.ceil(at/span),ms/1000-span]));
 let wall=0,host=0,nextTick=0;
 for(let i=0;i<duration/span;i++){
  const t=i*span;
  const lag=delays.get(i)??((Math.floor(t/period)!==Math.floor((t-span)/period) && t>0 && (!once || t<period+span))?stall:0);
  const missing=sourcePause*(repeatPause?Math.floor(t/period):Number(t>=4));
  host=Math.max(host,t+missing+(workerStall?lag:0));
  wall=Math.max(wall,host+(workerStall?0:lag)+(t>=4?delayStep:0));
  ctx.state=(pauseAt&&wall>=pauseAt&&wall<pauseAt+2)?'suspended':'running';
  const freeze=freezeAt||pauseAt;
  const frozen=freeze?Math.min(2,Math.max(0,wall-freeze)):0;
  ctx.currentTime=Math.floor((wall-frozen)*(1+drift)*hz/128)*128/hz;
  alive=alive.filter(a=>{if(a.stopped)return false;if(a.end>ctx.currentTime)return true;a.onended?.();return false});
  if(!alive.length&&(freeze&&wall>=freeze&&wall<freeze+2))end=0;
  while(timerMs && nextTick<=wall*1000){p.tick(nextTick);nextTick+=timerMs}
  p.push(input,Math.floor(host*1000),0,wall*1000,profile===48?Math.round((host-t-missing+span)*1000):null);
  high=Math.max(high,p.queued);
  if(t<duration-5)before=played;
 }
 assert.equal(overlap,0);
 assert(played-before>150,'playback must continue after a stall');
 assert(p.queued<=p.limit+.23);
 console.log(name,'gaps',p.gaps,'empty ms',Math.round(p.gapTime*1000),'resets',p.resets,'ms removed',Math.round(p.discarded/48),'max queue ms',Math.round(high*1000),'final ms',Math.round(p.queued*1000));
 if(name==='regular arrival')assert(allocations<12 && played>4000);
 return {p,holes,high}
}
for(const [n,hz,drift] of [[480,48000,0],[505,48000,0],[505,44100,.001],[256,48000,-.001],[1024,48000,0]]){
 const {p,holes,high}=run({name:'Video sync '+n+' / '+hz,profile:48,n,hz,drift,duration:90});
 assert.equal(holes,0);assert.equal(p.gaps,0);assert.equal(p.discarded,0);
 assert.equal(p.input.byteLength,65536);assert(high<.070);
 if(!drift)assert.equal(p.ratio,1);
}
for(const workerStall of [false,true]){
 const {p,high}=run({name:workerStall?'Video delayed pulls':'Video Wi-Fi delays',profile:48,n:505,
   arrivals:{2:33,5:64,10:108,16:188,22:625},workerStall,duration:40});
 assert(p.discarded>0);assert(high<=.105);assert(p.queued<.060);assert.equal(p.target,.048);
 assert(p.gaps<=4);assert.equal(p.resets,0);
}
for(const params of [{name:'Video clock freeze',freezeAt:3},{name:'Video phone suspension',pauseAt:3}]){
 const {p,high}=run({...params,profile:48,n:505,duration:16});
 assert.equal(p.waits,1);assert.equal(p.resets,1);
 assert(high<=.105 && p.queued<.060);
}
const changed=run({name:'Video persistent delay shift',profile:48,n:505,delayStep:.12,duration:20});
assert.equal(changed.p.gaps,1);
assert(changed.p.gapTime<.4 && changed.p.queued<.060);
// A permanent offset larger than the stale threshold must not suppress
// delivery for the entire 10-second delay measurement window.
for(const [profile,delayStep] of [[65,.4],[125,1.2]]){
 const {p}=run({name:'Persistent delay shift '+profile,profile,delayStep,n:480,duration:12});
 assert.equal(p.gaps,1);
 assert(p.gapTime<delayStep+p.limit+.25);
 assert(p.discarded<=.22*48000);
}
// A complete FLAC packet holds 21.3 ms. Even with resampling, schedule
// enough of that block to cover an arrival interval at the buffer target.
for(const hz of [48000,44100]){
 const {p,holes}=run({name:'FLAC 125 ms interval '+hz,hz,n:1024,duration:12,arrivals:{3:125}});
 assert.equal(holes,0);assert.equal(p.gaps,0);assert.equal(p.discarded,0);
}
const normalVideo=run({name:'Video 33 ms intervals',profile:48,n:505,arrivals:{2:33,4:33,6:33,8:33}});
assert.equal(normalVideo.p.gaps,0);
assert.equal(normalVideo.p.discarded,0);
// Replay a cluster of measured arrival intervals. Leave time for the
// reserve to return to normal, and ensure little audio is left unscheduled.
for(const n of [480,505]){
 const burst=run({name:'Clustered delays '+n,profile:48,n,duration:38,
   arrivals:{3:50,5:144,7:89,9:109,11:75,13:70,15:72,17:87}});
 assert(burst.p.gaps<=3 && burst.p.resets===0);
 assert(burst.high<=.125 && burst.p.queued<.060 && burst.p.target===.048);
 assert(burst.p.lastDepth-burst.p.lastScheduled<.003);
}
const hiddenVideo=run({name:'Video with throttled timers',profile:48,n:480,timerMs:1000,duration:40});
assert.equal(Math.round(hiddenVideo.p.target*1000),72);
assert.equal(hiddenVideo.p.gaps,0);
assert(hiddenVideo.high<=.080);
// These are individual observed intervals, not a full trace of the stream.
for(const n of [1017,1024]){
 const short=run({name:'short delivery stalls '+n,profile:190,n,arrivals:{4:132,6:157,8:161,10:164}});
 assert.equal(short.holes,0);assert.equal(short.p.gaps,0);assert.equal(short.p.discarded,0);
 const long=run({name:'625 ms delivery interval '+n,profile:190,n,arrivals:{4:625,12:625}});
 assert.equal(long.holes,1);assert.equal(long.p.gaps,1);assert.equal(long.p.discarded,0);
}
const risk=run({name:'early jitter before a longer stall',duration:100,profile:190,arrivals:{1:72,3:79,18:225}});
assert.equal(risk.holes,0);assert.equal(risk.p.gaps,0);
assert(risk.high>.235 && risk.high<.30);
assert.equal(risk.p.target,.190);assert(risk.p.queued<.225);
const slow=run({name:'one-second browser timers',timerMs:1000,profile:190});
assert.equal(slow.p.target,.270);assert(slow.p.queued>.235 && slow.high<.29);
assert.equal(slow.p.gaps,0);
const hidden=new Playout({sampleRate:48000,currentTime:0},190);
hidden.setHidden(true);
assert.equal(hidden.reserve(0,0),.080);
assert.equal(hidden.reserve(1000,.05),.080);
assert.equal(hidden.reserve(1100,.05),.080);
assert.equal(hidden.reserve(2000,.05),.160);
hidden.setHidden(false);
assert.equal(hidden.reserve(8000,0),0);
for(const params of [
 {name:'regular arrival',duration:90},
 {name:'85 ms bursts',stall:.085},
 {name:'fast phone clock',duration:300,drift:.001,n:480,hz:44100},
 {name:'slow phone clock',duration:300,drift:-.001},
 {name:'fast setting',profile:65,stall:.025}
]){
 const {p,holes}=run(params);
 assert.equal(holes,0);assert.equal(p.gaps,0);assert.equal(p.discarded,0);
}
for(const params of [
 {name:'570 ms stalls',stall:.57},
 {name:'1.16 s stalls',stall:1.16,profile:190,duration:90},
 {name:'PC capture pause',sourcePause:.35},
 {name:'recovery to baseline',once:true,stall:.57,duration:300}
]){
 const {p,holes}=run(params);
 assert.equal(holes,1);assert.equal(p.gaps,1);assert.equal(p.discarded,0);
 if(params.once)assert(p.queued<.17);
}
for(const params of [{name:'render clock frozen',freezeAt:3},{name:'iOS interruption',pauseAt:3}]){
 const {p}=run(params);assert.equal(p.waits,1);assert.equal(p.resets,1);assert(p.queued<.2)
}
const severe=run({name:'repeated long Wi-Fi pauses',duration:60,stall:1.55});
assert(severe.p.gaps<=2&&severe.p.discarded<48000&&severe.p.resets===0);
const long=run({name:'long outage',duration:18,period:12,stall:3});
assert(long.p.discarded>0&&long.p.gaps===1);

const pause=run({name:'570 ms missing capture',sourcePause:.57,duration:15}).p;
assert(pause.gapTime>.52 && pause.gapTime<.62);
assert.equal(pause.target,.125);assert(pause.queued<.16);
assert(pause.events[0].capture>.57 && pause.events[0].arrival>.57);
assert(pause.events[0].queue>.10 && pause.events[0].queue<.16);
const pulls=run({name:'570 ms delayed pulls',workerStall:true,stall:.57}).p;
assert.equal(pulls.gaps,1);assert(pulls.target>.55);assert.equal(pulls.discarded,0);
const repeated=run({name:'repeated capture pauses',repeatPause:true,sourcePause:.8}).p;
assert.equal(repeated.events.length,5);
assert.equal(repeated.events[0].id,repeated.gaps);
assert.equal(repeated.events[4].id,repeated.gaps-4);
assert.equal(repeated.limit,.74);assert.equal(repeated.target,.125);
const wrap=new Playout({sampleRate:48000,currentTime:0},125);
wrap.receive(0xffffffff,100,0);wrap.receive(0,50,0);
assert.equal(wrap.resets,0);assert.equal(wrap.maxFlight,100);
wrap.receive(2,20,480);assert.equal(wrap.resets,1);assert.equal(wrap.skipped,480);

// An isolated stall should shed its excess reserve soon after delivery
// stabilises. A second, slightly smaller stall should keep that reserve.
const recovered=run({name:'single outage recovery',duration:90,once:true,stall:.57}).p;
assert.equal(recovered.gaps,1);
assert.equal(recovered.target,.125);
assert(recovered.queued<.18 && !recovered.discarded);
const recurring=run({name:'similar recurring outages',duration:46,arrivals:{4:596,13:578,32:589}}).p;
assert.equal(recurring.gaps,1);
assert(recurring.target>.60 && !recurring.discarded);

// Two receivers with unrelated local clocks, different output latencies
// and opposite clock drift. One joins after playback has already started.
// Include PC u32 rollover and a delayed asymmetric clock probe.
function synced({hz,ppm,offset,latency,join=0,trim=0,timestamp=false}){
 const speed=1+ppm/1e6, browserSpeed=1-ppm/2e6;
 let wall,now,peakError=0,scheduled=0;
 const active=[];
 const ctx={sampleRate:hz,currentTime:0,outputLatency:latency/1000,state:'running',
  createBuffer(_,size){const channels=[new Float32Array(size),new Float32Array(size)];
   return {getChannelData:i=>channels[i],duration:size/hz}},
  createBufferSource(){return {connect(){},stop(){this.stopped=true},
   start(at,_,duration){
    assert(at>=ctx.currentTime);
    this.end=at+(duration??this.buffer.duration);
    scheduled++;active.push(this);
   }}}};
 if(timestamp){
  ctx.getOutputTimestamp=()=>({contextTime:ctx.currentTime-latency/1000,performanceTime:now});
  ctx.outputLatency=0;
 }
 const p=new Playout(ctx,250,trim);
 const pc=t=>(0xfffff000+t)>>>0;
 const input=new Int16Array(960);
 for(let t=join;t<120000;t+=10){
  wall=Math.max(wall||0,t+15+(t%90===0?17:0));
  now=offset+wall*browserSpeed;
  ctx.currentTime=5+wall*speed/1000;
  while(active[0]?.end<=ctx.currentTime)active.shift().onended();
  if((t-join)%2000===0){
   const delay=(t-join)%10000===2000?120:2;
   p.observeClock(pc(wall-2),now-delay-2,now);
  }
  p.push(input,pc(t),0,now);
  const next=p.end/hz+(p.write-p.read-p.frac)/48000/p.ratio;
  const audible=(next-5)*1000/speed+latency;
  peakError=Math.max(peakError,Math.abs(audible-(t+10+250+trim)));
 }
 assert.equal(p.resets,0);assert.equal(p.gaps,0);assert.equal(p.discarded,0);
 assert(scheduled>5000 && peakError<6,'clock error '+peakError);
 const reportTime=now;
 p.beginReport(reportTime);
 const metrics=p.takeReport(reportTime+2000);
 assert.equal(metrics.target_ms,250);assert.equal(metrics.preset_ms,250);
 console.log('Synced playback',hz,'Hz, peak timing error',peakError.toFixed(2),'ms');
 // A skipped block starts a new timeline. Late samples never move it.
 p.receive(0,1,0);p.receive(2,1,480);
 assert(active.every(node=>node.stopped));
 const before=scheduled;
 const missed=p.discarded;
 p.push(input,pc(wall-400),0,now);
 assert.equal(scheduled,before);assert.equal(p.discarded,missed+480);
 p.push(input,pc(wall-15),0,now);
 assert(!p.pending && Math.abs(p.queued-(.235+(trim-latency)/1000+.010))<.004);
}
synced({hz:48000,ppm:500,offset:82000,latency:18,trim:5});
synced({hz:44100,ppm:-500,offset:300,latency:45,trim:-10,join:10100,timestamp:true});
