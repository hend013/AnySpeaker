// The HTTP LAN player has no secure-context AudioWorklet. Use a stereo FIFO
// and schedule contiguous chunks aligned to the hardware rendering clock.
class Playout {
  constructor(context, preset, trimMs = 0, reuse = null) {
    this.ctx = context;
    this.hz = context.sampleRate || 48000;
    this.base = preset / 1000;
    this.video = preset === 48;
    this.balanced = preset === 125;
    this.smooth = preset === 190;
    this.sync = preset === 250;
    if(this.sync){
      this.trimMs=trimMs;
      this.clocks=[];
    }
    this.limit = this.video ? .096 : preset <= 80 ? .24 : preset >= 190 ? 2.0 : .74;
    this.severeAt = -Infinity;
    this.target = this.base;
    this.end = 0; // integer output frames
    // PCM24 carries fractional 16-bit units. Preserve them through resampling.
    const compatible = reuse?.ctx===context && reuse.video===this.video && !reuse.active.size;
    this.input = compatible ? reuse.input : new Float32Array(2 * (this.video ? 8192 : 131072));
    this.mask = this.input.length / 2 - 1;
    this.read = this.write = this.frac = 0;
    this.gaps = this.resets = this.discarded = this.waits = 0;
    this.pending = true;
    this.ratio = 1;
    this.peak = this.lastNet = this.lastPC = this.lastAudio = null;
    this.maxArrival = this.maxSender = this.maxDispatch = this.maxTimer = 0;
    this.recentJitter = 0;
    this.active = new Set();
    // AudioBufferSourceNodes are single use. Refill only buffers whose
    // sources have ended, and share a single completion handler.
    this.pool = compatible ? reuse.pool : [];
    const owner = this;
    this.recycle = function(){
      if(owner.active.delete(this) && owner.pool.length<16)owner.pool.push(this.buffer);
    };
    this.events = [];
    this.lastDepth = this.inFlight = this.maxFlight = this.skipped = 0;
    this.lastSeq = null;
    this.tickAt = null;
    this.timerDelay = 0;
    this.hidden = false;
    this.lateTicks = this.ticksSincePacket = this.lastScheduled = 0;
    this.slowUntil = this.jitterUntil = this.lastSpike = -Infinity;
    this.catchUp = 0;
    this.minDelay = Infinity;
    this.baselineAt = 0;
    this.hold = this.windowStart = this.high = 0;
    this.lastBurst = -Infinity;
    this.fade = true;
    this.interrupted = false;
    this.inGap = false;
    this.gapTime = 0;
  }

  tick(nowMs) {
    this.timerDelay = this.tickAt===null ? 0 : Math.max(0,nowMs-this.tickAt-100);
    this.ticksSincePacket++;
    // One late callback can be a transient stall. Two consecutive late
    // callbacks suggest a slower timer cadence, even if audio still arrives.
    const late=this.timerDelay>=200;
    this.lateTicks=late?this.lateTicks+1:0;
    if(this.lateTicks>=2)this.slowUntil=nowMs+5000;
    this.maxTimer = Math.max(this.maxTimer,this.timerDelay/1000);
    if(this.measure && this.tickAt>=this.measure.start){
      this.measure.timer=Math.max(this.measure.timer,this.timerDelay);
      if(late)this.measure.lateTicks++;
    }
    this.tickAt = nowMs;
  }

  setHidden(hidden){
    this.hidden=Boolean(hidden);
    if(this.measure && this.hidden)this.measure.hidden=true;
  }

  slowTimers(nowMs){
    return nowMs<this.slowUntil;
  }

  // Timer throttling alone does not mean a second of audio was lost.
  // Add a bounded margin and build it with the existing clock correction.
  reserve(nowMs,delivery){
    const slow=this.hidden || this.slowTimers(nowMs);
    if(this.video){
      // A second distinct delivery spike means the link is still unstable.
      // Keep the reserve through nearby bursts instead of chasing each one.
      if(delivery>=.030 && nowMs-this.lastSpike>=200){
        if(slow || nowMs-this.lastSpike<10000)this.jitterUntil=nowMs+7000;
        this.lastSpike=nowMs;
      }
      if(nowMs<this.jitterUntil)return this.limit-this.base;
      if(nowMs-this.lastSpike<5000)return .028;
      return slow ? .024 : 0;
    }
    if(!this.smooth && !this.balanced)return 0;
    if(this.balanced)return slow ? .045 : 0;
    // Look for separate delivery spikes. Ignore catch-up packets belonging
    // to the same burst and intervals explained by missing capture time.
    if(delivery>=.040 && nowMs-this.lastSpike>=250){
      if(nowMs-this.lastSpike<=4000)this.jitterUntil=nowMs+5000;
      this.lastSpike=nowMs;
    }
    return (slow ? .080 : 0)+(nowMs<this.jitterUntil ? .080 : 0);
  }

  // Shared reports use fresh counters. The diagnostics displayed on the
  // phone keep their own full-session history even when sharing is off.
  beginReport(nowMs){
    this.measure={start:this.measure?.start??nowMs,clock:this.measure?.clock??this.ctx.currentTime,
      capture:0,arrival:0,dispatch:0,timer:0,flight:0,lateTicks:0,hidden:this.hidden,
      gaps:this.gaps,waits:this.waits,resets:this.resets,discarded:this.discarded,
      skipped:this.skipped,empty:0};
  }

  takeReport(nowMs){
    const m=this.measure;
    const latest=this.gaps>m.gaps?this.events[0]:null;
    this.beginReport(nowMs);
    return {
      kind:'adaptive',preset_ms:Math.round(this.base*1000),
      target_ms:Math.round(this.target*1000),queued_ms:Math.round(this.queued*1000),
      flight_ms:m.flight,sample_rate:this.hz,speed_ppm:Math.round((this.ratio-1)*1e6),
      ...(m.ageMs!=null ? {capture_age_ms:m.ageMs} : {}),
      capture_max_ms:Math.round(m.capture*1000),arrival_max_ms:Math.round(m.arrival*1000),
      dispatch_max_ms:m.dispatch,timer_max_ms:Math.round(m.timer),
      late_timer_ticks:m.lateTicks,page_hidden:m.hidden,
      underruns:this.gaps-m.gaps,empty_ms:Math.round(m.empty*1000),
      resets:this.resets-m.resets,interruptions:this.waits-m.waits,
      discarded_ms:Math.round((this.discarded-m.discarded)/48),
      skipped_ms:Math.round((this.skipped-m.skipped)/48),
      latest_underrun:latest?{
        capture_ms:Math.round(latest.capture*1000),arrival_ms:Math.round(latest.arrival*1000),
        dispatch_ms:latest.dispatchMs,timer_ms:Math.round(latest.timerMs),
        prior_queue_ms:Math.round(latest.queue*1000),
        prior_scheduled_ms:Math.round(latest.scheduled*1000),
        timer_ticks:latest.ticks,page_hidden:latest.hidden,slow_timers:latest.slow
      }:null
    };
  }

  receive(seq, flightMs, skippedFrames) {
    this.inFlight = flightMs;
    this.maxFlight = Math.max(this.maxFlight,flightMs);
    if(skippedFrames || (this.lastSeq!==null && seq!==((this.lastSeq+1)>>>0))){
      // The desktop skipped stale audio. Start at the live edge even when
      // the old timeline still has scheduled audio.
      this.skipped += skippedFrames;
      this.reset();
      this.target = this.video ? this.limit : this.base;
      this.lastNet = this.peak = null;
      this.minDelay = Infinity;
    }
    this.lastSeq = seq;
  }

  get queued() {
    return Math.max(0, this.end / this.hz - this.ctx.currentTime) +
           Math.max(0, this.write - this.read - this.frac) / 48000;
  }

  reset() {
    // A true interruption is a new timeline. Never replay seconds of old
    // audio or discard a recurring fraction of an otherwise healthy stream.
    this.finishGap(this.ctx.currentTime);
    this.discarded += this.write - this.read;
    this.discarded += Math.round(Math.max(0,this.end/this.hz-this.ctx.currentTime)*48000);
    for(const node of this.active){node.onended=null;node.stop()}
    this.active.clear();
    this.end=0;
    this.read = this.write;
    this.frac = 0;
    this.pending = this.fade = true;
    this.renderMs = this.staleSince = null;
    this.ratio = 1;
    this.skewMs = null;
    this.high = 0;
    this.catchUp = 0;
    this.lastSpike=this.jitterUntil=-Infinity;
    this.ticksSincePacket=this.lastScheduled=0;
    this.resets++;
  }

  finishGap(at){
    if(!this.inGap)return;
    const end=this.end/this.hz;
    this.gapTime+=Math.max(0,at-end);
    if(this.measure)this.measure.empty+=Math.max(0,at-Math.max(this.measure.clock,end));
    this.inGap=false;
  }

  pause(){
    if(!this.interrupted){
      this.waits++;
      this.reset();
      this.interrupted=true;
    }
    this.lastNet=null;
  }

  push(samples, pcMs, dispatchMs, nowMs, ageMs=null) {
    const clock = this.ctx.currentTime;
    const count = samples.length / 2;
    const span = count / 48000;
    if (!Number.isInteger(count) || count < 1 || count > 48000) return;
    if(this.video){
      this.renderMs=null;
      if(ageMs===0xffffffff)ageMs=null;
      // One unusually large PCM packet must not consume the whole FIFO.
      if(span>.100){
        this.discarded+=count;
        this.reset();
        return;
      }
    }
    // On iOS the rendering clock can freeze while the socket keeps delivering.
    // Do not schedule old packets against a stopped clock.
    if(this.lastAudio!==clock){
      this.lastAudio=clock;
      this.advancedAt=nowMs;
    }
    if ((this.ctx.state && this.ctx.state !== 'running') || nowMs-this.advancedAt>(this.video?48:240)) {
      this.pause();
      this.discarded += count;
      return;
    }
    if (this.interrupted) {
      this.interrupted = false;
      this.peak = null;
      this.minDelay=Infinity;
      this.baselineAt=nowMs;
    }
    const gap = this.lastNet === null ? 0 : (nowMs-this.lastNet)/1000;
    const sent = this.lastNet === null ? 0 : ((pcMs-this.lastPC)>>>0)/1000;
    const firstPacket = this.lastNet === null;
    if(this.measure){
      const m=this.measure;
      if(!firstPacket && this.lastNet>=m.start){
        m.arrival=Math.max(m.arrival,gap);
        m.capture=Math.max(m.capture,sent);
      }
      m.dispatch=Math.max(m.dispatch,dispatchMs);
      m.flight=Math.max(m.flight,this.inFlight);
      if(this.video)m.ageMs=ageMs;
    }
    this.maxArrival = Math.max(this.maxArrival,gap);
    this.maxSender = Math.max(this.maxSender,sent);
    this.maxDispatch = Math.max(this.maxDispatch,dispatchMs);
    this.lastNet = nowMs;
    this.lastPC = pcMs;
    this.recentJitter=Math.max(this.recentJitter,gap-Math.max(sent,span));
    if(this.sync){
      this.checkUnderrun(clock,span,sent,gap,dispatchMs,nowMs);
      return this.align(samples,pcMs,nowMs);
    }
    // Clock offsets cancel. A slowly rising baseline accommodates clock skew.
    // A delayed capture pull can look like a fresh packet. Include the
    // age of the first sample when the source provides a timestamp.
    const delay = (nowMs - pcMs + (ageMs??0))/1000;
    if (this.peak===null || Math.abs(delay-this.peak)>30){
      // On PC clock rollover the old ten-second minimum is invalid too.
      this.minDelay=this.peak=delay;
      this.baselineAt=nowMs;
    }
    this.peak=Math.min(delay,this.peak+Math.min(gap,.1)*.0005);
    this.minDelay=Math.min(this.minDelay,delay);
    if(nowMs-this.baselineAt>10000){
      this.peak=this.minDelay;
      this.minDelay=delay;
      this.baselineAt=nowMs;
    }
    const late = delay-this.peak;
    // Missing source time cannot be recovered by building a larger queue.
    // If the PC was only delayed pulling samples, a subsequent burst of
    // short pull intervals reveals how much audio was actually buffered.
    this.catchUp = ageMs!=null || firstPacket || sent>span+.05 ? 0 :
      Math.max(0,this.catchUp+span-sent-.0005);
    const delivery = gap-Math.max(span,sent);
    const variation = Math.max(late,delivery,this.catchUp);
    // Only increase the balanced ceiling after separate severe outages.
    // Delayed packets in a single TCP burst must not be counted repeatedly.
    if (this.balanced && delivery > .69 && delivery < 2.1) {
      if (clock-this.severeAt<45) this.limit=2;
      this.severeAt=clock;
    }
    const floor=this.base+this.reserve(nowMs,delivery);
    const desired = Math.min(this.limit, Math.max(floor, variation+(this.video ? .022 : .063)));
    // A single outage should not add a minute of unnecessary latency.
    // Extend the hold on separate, comparable bursts, even if the second
    // one is slightly shorter and would not raise the existing target.
    if(!this.video && desired>floor && desired>=this.target-.040 && clock-this.lastBurst>1){
      if(clock-this.lastBurst<30)this.hold=Math.max(this.hold,clock+30);
      this.lastBurst=clock;
    }
    if (desired>this.target) {
      this.target=desired;
      this.hold=Math.max(this.hold,clock+(this.video ? 1 : this.smooth ? 25 : 10));
    } else if (clock>this.hold) {
      this.target=Math.max(this.base,desired,this.target-(this.video ? .008 : .010)*span);
      if(this.balanced && this.target<.74 && this.queued<.76 && clock-this.severeAt>45)this.limit=.74;
    }
    this.checkUnderrun(clock,span,sent,gap,dispatchMs,nowMs);
    // Discard the oldest part of a catch-up burst before restarting.
    // A persistent delay shift would otherwise discard fresh audio until
    // the next baseline window, even after delivery has become regular.
    const stale=this.video ? Math.max(0,this.target-span-.008) : this.limit+.1;
    if(this.pending && late>stale){
      this.staleSince??=nowMs;
      if(nowMs-this.staleSince<200){
        this.discarded+=count+this.write-this.read;
        this.read=this.write;
        this.frac=0;
        return;
      }
      this.minDelay=this.peak=delay;
    }
    this.staleSince=null;
    if (this.write-this.read+count>this.mask ||
        (this.video ? this.queued+span>.125 : this.queued>this.limit+.22)) {
      this.reset();
    }
    this.enqueue(samples,ageMs,dispatchMs);
  }

  checkUnderrun(clock,span,sent,gap,dispatchMs,nowMs){
    if (!this.pending && this.end<=Math.round(clock*this.hz)) {
      this.gaps++;
      if(this.video && sent<span+.022){
        // An actual underrun costs much more than a small temporary reserve.
        // Rebuild it now while playback is already waiting for samples.
        this.target=this.limit;
        this.hold=clock+4;
      }
      const overdue=this.tickAt===null?0:Math.max(0,nowMs-this.tickAt-100);
      const recent=this.tickAt!==null && nowMs-this.tickAt<150?this.timerDelay:0;
      this.events.unshift({id:this.gaps,at:clock,capture:sent,arrival:gap,dispatchMs,
        scheduled:this.lastScheduled,ticks:this.ticksSincePacket,
        hidden:this.hidden,slow:this.slowTimers(nowMs),
        timerMs:Math.max(overdue,recent),queue:this.lastDepth,state:this.ctx.state||'running'});
      if(this.events.length>5)this.events.pop();
      this.inGap=true;
      this.pending=this.fade=true;
      this.high=0;
    }
    this.ticksSincePacket=0;
  }

  observeClock(pc, sent, now){
    // Compare clocks at the midpoint of the shortest recent round trip.
    // Expire old estimates so the phones' independent clocks can drift.
    const rtt=now-sent;
    if(!Number.isInteger(pc) || pc<0 || pc>0xffffffff || rtt<0 || rtt>200)return;
    this.clocks.push({pc,mid:sent+rtt/2,rtt});
    while(this.clocks.length>6 || now-this.clocks[0].mid>12000)this.clocks.shift();
    this.anchor=this.clocks.reduce((a,b)=>b.rtt<=a.rtt ? b : a);
  }

  align(samples,pcMs,nowMs){
    const count=samples.length/2, now=this.ctx.currentTime;
    const ref=this.anchor;
    if(!ref || nowMs-ref.mid>20000){
      this.discarded+=count;
      return;
    }
    // A signed delta on the wrapping u32 PC clock handles rollover. Refer
    // to the sample at the speakers when the browser exposes that clock.
    const due=ref.mid+((pcMs-ref.pc)|0)+this.base*1000+this.trimMs;
    const stamp=this.ctx.getOutputTimestamp?.();
    const start=stamp?.contextTime>0 && Math.abs(nowMs-stamp.performanceTime)<100 ?
        stamp.contextTime+(due-stamp.performanceTime)/1000 :
        now+(due-nowMs)/1000-(this.ctx.outputLatency||0)-(this.ctx.baseLatency||0);
    if(start<now+.006 || start>now+.5 || count>4800){
      this.discarded+=count;
      return;
    }
    const fifo=(this.write-this.read-this.frac)/(48000*this.ratio);
    const error=(this.end/this.hz+fifo-start)*1000;
    // Re-anchor after a seek, clock discontinuity or interruption. Never
    // play late packets at a different offset on each device.
    if(!this.pending && Math.abs(error)>40)this.reset();
    if(this.pending){
      this.discarded+=this.write-this.read;
      this.read=this.write;
      this.frac=0;
      this.finishGap(start);
      this.end=Math.round(start*this.hz);
      this.pending=false;
      this.skewMs=0;
      this.ratio=1;
    }else{
      this.skewMs+=.05*(error-this.skewMs);
      this.ratio=1+Math.max(-.006,Math.min(.006,this.skewMs*.0005));
    }
    this.enqueue(samples);
  }

  enqueue(samples,ageMs,dispatchMs){
    const count=samples.length/2;
    const at=(this.write & this.mask)*2;
    const first=Math.min(samples.length,this.input.length-at);
    if (first===samples.length) this.input.set(samples,at);
    else {
      this.input.set(samples.subarray(0,first),at);
      this.input.set(samples.subarray(first),0);
    }
    this.write+=count;

    this.pump();
    this.lastDepth=this.queued;
    if(this.video && !this.pending && ageMs!=null){
      // The timestamp refers to the start of this block, so only the audio
      // ahead of it in the queue contributes to its estimated delay.
      this.renderMs=ageMs+dispatchMs+1000*Math.max(0,this.lastDepth-count/48000);
    }
    this.lastScheduled=Math.max(0,this.end/this.hz-this.ctx.currentTime);
  }

  pump(){
    const now=this.ctx.currentTime;
    const quantum=this.video ? 512 : 1024;
    if(this.pending){
      // Wait for real samples. Do not add the full target again on top of
      // a catch-up burst. A short guard protects the first rendering quantum.
      if ((this.write-this.read)/48000 < this.target-(this.video ? .008 : .010)) return;
      const start=Math.ceil((now+(this.video ? .006 : .012))*this.hz/128)*128;
      this.finishGap(start/this.hz);
      this.end=Math.max(start,this.end);
      this.pending=false;
      this.windowStart=now;
      this.high=0;
      this.ratio=1;
    }
    const depth=this.queued;
    this.high=Math.max(this.high,depth);
    // Take one high-water sample per interval. A group of packets delivered
    // together must not count as dozens of independent clock observations.
    if(!this.sync && now-this.windowStart>=(this.video ? .25 : .5)){
      const error=this.high-this.target;
      // Approach a higher Smooth target sooner without exceeding the
      // existing 0.6% slowdown or inserting a break in scheduled audio.
      const gain=this.video ? .30 : error>.04 || this.smooth && error<0 ? .16 : .08;
      const correction=Math.sign(error)*Math.max(0,Math.abs(error)-(this.video ? .007 : .018))*gain;
      const wanted=Math.min(this.video ? 1.006 : 1.012,Math.max(.994,1+correction));
      this.ratio+=(wanted-this.ratio)*(this.video ? .45 : .28);
      this.windowStart=now;
      this.high=depth;
    }
    const step=48000/this.hz*this.ratio;
    // Carry interpolation phase across chunks. Each Web Audio source runs
    // at unity rate and ends at the exact integer frame the next one starts.
    while(true){
      const available=this.write-this.read;
      // Schedule complete FLAC blocks immediately. When resampling needs
      // lookahead, a partial buffer avoids stranding nearly 21 ms in the
      // FIFO. Keep a minimum size so tiny packets don't flood Web Audio.
      const exact=step===1 && this.frac===0;
      const frames=Math.min(quantum,exact?available:Math.floor((available-this.frac-1)/step));
      if(frames<(this.video || this.sync ? 128 : 512))break;
      const b=this.pool.pop() || this.ctx.createBuffer(2,quantum,this.hz);
      const left=b.getChannelData(0),right=b.getChannelData(1);
      let pos=this.frac;
      // Most music plays at 48 kHz with no drift correction. Avoid a
      // second stereo read and interpolation for each of these samples.
      if(step===1 && pos===0 && !this.fade){
        for(let i=0;i<frames;i++){
          const a=((this.read+i)&this.mask)*2;
          left[i]=this.input[a]/32768;
          right[i]=this.input[a+1]/32768;
        }
        pos=frames;
      }else for(let i=0;i<frames;i++,pos+=step){
        const j=Math.floor(pos), fraction=pos-j;
        const a=((this.read+j)&this.mask)*2, z=((this.read+j+1)&this.mask)*2;
        const gain=(this.fade && i<128 ? i/128 : 1)/32768;
        left[i]=(this.input[a]+fraction*(this.input[z]-this.input[a]))*gain;
        right[i]=(this.input[a+1]+fraction*(this.input[z+1]-this.input[a+1]))*gain;
      }
      this.fade=false;
      this.read+=Math.floor(pos);
      this.frac=pos-Math.floor(pos);
      const src=this.ctx.createBufferSource();
      src.buffer=b;
      src.connect(this.ctx.destination);
      this.active.add(src);
      src.onended=this.recycle;
      if(frames===quantum)src.start(this.end/this.hz);
      else src.start(this.end/this.hz,0,frames/this.hz);
      this.end+=frames;
    }
  }
}
