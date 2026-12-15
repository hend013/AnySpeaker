const fs=require('node:fs'),vm=require('node:vm'),assert=require('node:assert/strict');
const { page, read } = require('./player-source.cjs');
const html = page();
const js = html.split('<script>')[1].split('</script>')[0];
let socket,peer,beat,probe,draw,startTimes=[],clock=0,chartHeight=0,packets=0;
let pairBeat,progressTick,token='0123456789abcdef'.repeat(2);
const listen=mode=>'listen:'+token+':'+mode;
const nodes={},timers=new Map(),listeners={};
const brush={fillRect(){},beginPath(){},moveTo(){},lineTo(x,y){chartHeight=Math.max(chartHeight,y-150)},stroke(){}};
const colours=new Map();
const documentElement={dataset:{accent:'#f58243'},style:{setProperty(k,v){colours.set(k,v)}}};
function get(name){
 return nodes[name]??={dataset:{},setAttribute(k,v){this[k]=v},getAttribute(k){return this[k]},removeAttribute(k){delete this[k]},showModal(){this.open=true},close(){this.open=false;this.onclose?.()},append(child){child.parentElement=this},focus(){},blur(){},classList:{toggle(){}},getContext:()=>brush,click(){this.onclick()}};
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
get('#rtcNote').textContent=html.match(/id="rtcNote"[^>]*>([^<]+)/)[1];
get('#status').dataset.computer='Studio-PC';
let fetchMode='fail',finishLoad,playedFrames=0,bufferSeconds=.03,outputs=0;
const rx={packetsLost:0,silentConcealedSamples:0,packetsDiscarded:0,concealedSamples:0,concealmentEvents:0,jitter:0.006};
get('audio').play=async()=>{};
const context={
 MediaStream:class {},
 getComputedStyle:()=>({getPropertyValue(name){assert.equal(name,'--canvas');return '#242321'}}),
 async fetch(url){
   assert.equal(url,'opus.wasm?v=1');
   if(fetchMode==='fail')throw Error('unavailable');
   if(fetchMode==='wait')await new Promise(done=>{finishLoad=done});
   return {ok:true,arrayBuffer:async()=>Uint8Array.from(read('assets/opus.wasm')).buffer}
 },
 document:{documentElement,querySelector:get,hidden:false,addEventListener(name,fn){listeners[name]=fn}},location:{host:'localhost:8090',pathname:'/mock/'},
 window:{AudioContext:class {
   constructor(){outputs++}
   state='running';get currentTime(){return clock} resume(){} close(){}
   createBuffer(c,n,hz){return {getChannelData:()=>new Float32Array(n),duration:n/hz}}
   createBufferSource(){return {connect(){},stop(){},start(t,offset,duration){
     const span=duration??this.buffer.duration;
     startTimes.push({t,end:t+span});
     playedFrames+=Math.round(48000*span);
   }}}
 }},navigator:{audioSession:{type:'auto'}},performance:{now:()=>clock*1000+2000},
 WebSocket:class {
   constructor(url,protocol){assert.equal(url,'ws://localhost:8090/mock-stream');assert.equal(protocol,'anyspeaker-v3');socket=this}
   messages=[];readyState=1;send(m){this.message=m;this.messages.push(m)} close(){this.readyState=3}
 },
 RTCPeerConnection:class {
   constructor(config){peer=this;this.config=config}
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
 requestAnimationFrame(fn){draw=fn},
 setInterval(fn,ms){
   if(ms===2000){
     if(!pairBeat)pairBeat=fn;else beat=fn
   }else if(ms===100)probe=fn;else if(ms===250)progressTick=fn;
   return fn
 },
 clearInterval(fn){if(fn===pairBeat)pairBeat=null;if(fn===progressTick)progressTick=null},
 setTimeout(fn,ms){timers.set(fn,ms);return fn},clearTimeout(fn){timers.delete(fn)}
};
const rtcConstructor=context.RTCPeerConnection;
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
function contrast(a,b){
 function luminance(rgb){
   const [r,g,b]=rgb.map(c=>c/255).map(c=>c<=.04045?c/12.92:((c+.055)/1.055)**2.4);
   return .05+.2126*r+.7152*g+.0722*b;
 }
 const ratio=luminance(a)/luminance(b);
 return Math.max(ratio,1/ratio);
}
function checkTheme(pairing){
 assert.match(html,/color-scheme:light dark/);
 assert.match(html,/prefers-color-scheme:light/);
 assert.match(html,/--fill:AccentColor;--on-fill:AccentColorText/);
 for(const accent of ['#000000','#ffffff','#fffe80','#061232','#ff00ff','#00ff00','#3584e4','#f58243']){
   pairing.onmessage({data:'accent:'+accent});
   assert.equal(colours.get('--desktop-fill'),accent);
   const fill=accent.slice(1).match(/../g).map(c=>parseInt(c,16));
   const text=colours.get('--desktop-on-fill')==='#000'?[0,0,0]:[255,255,255];
   assert(contrast(fill,text)>=4.5);
   for(const [mode,canvas] of [['dark',[36,35,33]],['light',[250,249,246]]]){
     for(const part of ['accent','left','middle','right']){
       const colour=colours.get('--desktop-'+mode+'-'+part).match(/\d+/g).map(Number);
       assert(contrast(colour,canvas)>=(part==='accent'?4.5:3),accent+' '+mode+' '+part);
     }
   }
 }
 for(const bad of ['#fff','#123456; color:red','#xyzabc','red','#000000ff']){
   pairing.onmessage({data:'accent:'+bad});
   assert.equal(colours.get('--desktop-fill'),'#f58243');
 }
}
async function test(){
 const pairing=socket;
 assert.equal(get('#status').textContent,'Pairing…');
 pairing.onopen();
 assert.deepEqual(pairing.messages,['pair']);
 assert.equal(colours.get('--desktop-fill'),'#f58243');
 pairing.onmessage({data:'accent:#001122'});
 assert.equal(colours.get('--desktop-fill'),'#f58243');
 pairing.onmessage({data:'paired:invalid'});
 assert.equal(get('#status').textContent,'Pairing…');
 assert(!peer);
 pairing.onmessage({data:'paired:'+token});
 checkTheme(pairing);
 assert.deepEqual(pairing.messages,['pair','theme','mixer','now','reconnect','name:']);
 pairing.onmessage({data:'named:Device 1'});
 const mixer=data=>pairing.onmessage({data:'mix:'+data});
 // A browser that refuses autoplay must never take over the PC output.
 assert(!html.includes('id="resumeAudio"'));
 const element=get('audio'), playElement=element.play;
 let attempted=0;
 element.play=async()=>{attempted++;throw new Error('gesture required')};
 mixer('0:100:100');
 await new Promise(resolve=>setImmediate(resolve));
 assert.equal(attempted,1);
 assert.equal(get('#status').textContent,'Paired with Studio-PC');
 assert.equal(get('#toggle').textContent,'Play');
 assert.equal(socket,pairing);
 assert(!peer && !timers.size && !element.controls);
 element.play=playElement;
 const track={id:'a'.repeat(32),title:'Moonrise',artist:'The Sunset Duo',
   album:'Summer',source:'VLC',playing:true,paused:false,rate:1.5,
   positionMs:2000,durationMs:3723000,canSeek:true};
 const nowPlaying=state=>pairing.onmessage({data:'now:'+JSON.stringify(state)});
 const jpeg='/9j/QQ==';
 const image=(id=track.id,bytes=jpeg)=>pairing.onmessage({data:'cover:'+id+':'+bytes});
 const panel=get('#nowPlaying'),cover=get('#cover'),seek=get('#seek'),progress=get('#progress');
 const timeline=get('#timeline'),elapsed=get('#elapsed'),duration=get('#duration');
 const title=get('#trackTitle'),artist=get('#trackArtist'),album=get('#trackAlbum');
 const icon=get('link[rel="icon"]').href='http://localhost:8090'+html.match(/rel="icon"[^>]*href="([^"]+)"/)[1];
 context.document.title='AnySpeaker';
 context.navigator.userAgent='Mozilla/5.0 (Linux; Android 14) Chrome/135.0 Mobile';
 let companion;
 context.Audio=class {
   constructor(src){companion=this;this.src=src}
   async play(){this.playing=true}
   pause(){this.playing=false}
   removeAttribute(k){delete this[k]}
   load(){this.loaded=true}
 };
 const handlers=new Map();
 const card=context.navigator.mediaSession={
   metadata:null,playbackState:'none',
   setActionHandler(action,fn){if(fn)handlers.set(action,fn);else handlers.delete(action)},
   setPositionState(state){this.position=state}
 };
 context.MediaMetadata=class {constructor(info){Object.assign(this,info)}};
 nowPlaying(track); image();
 assert(!title.textContent && !cover.src); // An idle pairing cannot show media.
 assert.equal(card.metadata,null);
 pairBeat();assert.equal(pairing.message,'ping:1');
 pairing.onmessage({data:'pong:1'});
 assert.equal(get('#share').checked,false);
 const stats=get('#stats'),showStats=get('#showStats');
 assert(!showStats.checked && stats.hidden);
 assert(get('#auto').checked);
 const name=get('#deviceName'),home=get('#nameHome'),row=get('#nameRow');
 assert.match(html,/id="deviceName"[^>]*maxlength="32"[^>]*autocomplete="off"/);
 assert.equal(name.value,'Device 1');
 get('#settings').click();get('#done').click();
 assert.deepEqual(pairing.messages.filter(m=>m.startsWith('name:')),['name:']);
 name.value='  Living  room  ';
 name.onkeydown({key:'Enter',preventDefault(){}});
 assert.equal(pairing.message,'name:Living  room');
 pairing.onmessage({data:'named:Living room'});
 assert.equal(name.value,'Living room');
 get('#settings').click();
 assert(get('#options').open);
 assert.equal(row.parentElement,get('#settingsName'));
 name.value='x'.repeat(40);name.onchange();
 assert.equal(pairing.message,'name:'+'x'.repeat(32));
 name.value='Kitchen';name.onchange();
 pairing.onmessage({data:'named:'+'x'.repeat(32)});
 assert.equal(name.value,'Kitchen');
 pairing.onmessage({data:'named:Kitchen'});
 get('#done').click();
 assert.equal(row.parentElement,home);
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
 assert.equal(socket.message,listen('rtc256'));
 nowPlaying(track); // A snapshot can beat the first Opus frame.
 assert(panel.hidden && !progressTick);
 image(track.id,'https://example.invalid/private.jpg');
 image('c'.repeat(32));
 assert(!cover.src);
 image();
 assert.equal(cover.src,'data:image/jpeg;base64,'+jpeg);
 cover.naturalWidth=256;cover.onload();
 assert(panel.hidden && !cover.hidden);
 assert.equal(card.metadata,null); // No lock-screen details during negotiation.
 peer.change('connected');
 const published=card.metadata;
 assert.equal(card.playbackState,'playing');
 assert.equal(published.title,track.title);
 assert.equal(published.album,track.album);
 assert.equal(published.artist,track.artist);
 assert.equal(published.artwork[0].src,cover.src);
 assert.equal(get('#status').textContent,'Playing from Studio-PC');
 const controls=get('#remote'),previous=get('#previousTrack'),next=get('#nextTrack'),playPause=get('#playPause');
 const down=get('#volumeDown'),up=get('#volumeUp'),slider=get('#volume'),level=get('#volumeLevel');
 const media=(properties)=>socket.onmessage({data:'media:'+JSON.stringify(properties)});
 const playing={available:true,playing:true,paused:false,toggle:true,next:true,previous:true,error:null};
 assert(!controls.hidden && playPause.disabled && previous.disabled && next.disabled);
 assert.equal(socket.message,'media:status');
 assert.equal(get('#toggle').textContent,'Stop Stream');
 const firstStream=socket;
 assert(!panel.hidden && !timeline.hidden && !seek.hidden && !seek.disabled && progress.hidden);
 assert.equal(title.textContent,'Moonrise');
 assert.equal(artist.textContent,'The Sunset Duo');
 assert.equal(album.textContent,'Summer');
 assert.equal(get('#trackSource').textContent,'VLC');
 assert.equal(get('#trackState').textContent,'Playing');
 assert.equal(elapsed.textContent,'0:02');
 assert.equal(duration.textContent,'1:02:03');
 assert.equal(seek['aria-valuetext'],'0:02 of 1:02:03');
 const timeBefore=clock;
 clock+=2;progressTick();
 assert.equal(elapsed.textContent,'0:05'); // Extrapolate the media player's rate.
 nowPlaying({...track,playing:false,paused:true,positionMs:5000});
 assert.equal(card.playbackState,'paused');
 assert.equal(card.metadata,published); // Progress updates must not reload the cover.
 assert(!progressTick);
 assert.equal(get('#trackState').textContent,'Paused');
 clock=timeBefore;
 const seekCount=()=>firstStream.messages.filter(m=>m.startsWith('media:seek:')).length;
 seek.value='96000';seek.oninput();
 nowPlaying({...track,positionMs:6000});
 progressTick();
 assert.equal(elapsed.textContent,'1:36');
 assert.equal(seek.value,'96000');
 assert.equal(seekCount(),0);
 seek.onchange();
 assert.equal(firstStream.message,'media:seek:'+track.id+':96000');
 seek.onchange();
 assert.equal(seekCount(),1);
 seek.value='24000';seek.oninput();seek.onpointercancel();seek.onchange();
 assert.equal(seek.value,'96000');
 assert.equal(seekCount(),1);
 seek.onpointerdown();seek.value='55000';seek.oninput();
 const replacement={...track,id:'b'.repeat(32),title:'<img src="art">',album:null,artist:null};
 nowPlaying(replacement);image();seek.value='55001';seek.oninput();seek.onpointerup();seek.onchange();
 assert.equal(seekCount(),1); // Never seek a replacement track.
 assert(!cover.src && cover.hidden && !artist.textContent && !album.textContent);
 assert.equal(title.textContent,replacement.title);
 assert.equal(card.metadata.title,replacement.title);
 assert.equal(card.metadata.artwork[0].src,icon);
 image(replacement.id);cover.onerror();
 assert.equal(card.metadata.artwork[0].src,icon);
 assert(!title.innerHTML && seek.value==='2000');
 nowPlaying({...replacement,canSeek:false});
 assert(!progress.hidden && seek.disabled && seek.hidden);
 assert.equal(progress.value,'2000');
 seek.value='4';seek.oninput();seek.onchange();
 assert.equal(seekCount(),1);
 nowPlaying({...replacement,durationMs:null});
 assert(seek.disabled && seek.hidden && progress.hidden && !timeline.hidden);
 assert.equal(elapsed.textContent,'Elapsed 0:02');
 assert(!duration.textContent);
 nowPlaying({...replacement,positionMs:null});
 assert(seek.disabled && seek.hidden && progress.hidden && !timeline.hidden);
 assert(!elapsed.textContent && duration.textContent==='Duration 1:02:03');
 nowPlaying({...replacement,positionMs:null,durationMs:null});
 assert(timeline.hidden && !progressTick && !panel.hidden);
 nowPlaying({...replacement,positionMs:5000000});
 assert.equal(elapsed.textContent,'1:02:03');
 nowPlaying(null);
 assert.equal(card.metadata.title,'AnySpeaker');
 assert.equal(card.metadata.artwork[0].src,icon);
 assert(!card.metadata.album && !card.metadata.artist);
 assert(panel.hidden && timeline.hidden && !progressTick && !title.textContent && !cover.src);
 assert(!seek['aria-valuetext'] && !progress['aria-valuetext']);
 nowPlaying(track);image();
 pairing.onmessage({data:'now:{'});
 assert(panel.hidden && !title.textContent && !cover.src);
 assert(firstStream===socket && !controls.hidden);
 assert(home.hidden);
 get('#settings').click();name.value='   ';get('#done').click();
 assert.equal(pairing.message,'name:');
 pairing.onmessage({data:'named:Device 1'});
 assert.equal(name.value,'Device 1');
 assert.equal(socket,firstStream);
 pairing.onmessage({data:'accent:#ffcd22'});
 assert.equal(colours.get('--desktop-fill'),'#ffcd22');
 assert.equal(socket,firstStream);
 assert.equal(get('#status').textContent,'Playing from Studio-PC');
 await media(playing);
 assert.equal(playPause['aria-label'],'Pause');
 const oldNext=handlers.get('nexttrack');
 oldNext();assert.equal(socket.message,'media:next');
 handlers.get('pause')();assert.equal(socket.message,'media:pause');
 playPause.click();assert.equal(socket.message,'media:pause');
 await media({...playing,paused:true,playing:false,previous:false});
 assert.equal(get('#status').textContent,'Media paused on Studio-PC');
 assert.equal(playPause['aria-label'],'Play');
 previous.click();assert.equal(socket.message,'media:pause'); // Unavailable actions stay disabled.
 playPause.click();assert.equal(socket.message,'media:play');
 await media(playing);
 previous.click();assert.equal(socket.message,'media:previous');
 next.click();assert.equal(socket.message,'media:next');
 await media({...playing,error:'This control is unavailable.'});
 assert.match(get('#mediaStatus').textContent,/unavailable/);
 await media({available:false});
 assert(playPause.disabled && previous.disabled && next.disabled);
 assert.match(get('#mediaStatus').textContent,/media player/);
 await socket.onmessage({data:'media:not JSON'});
 assert.equal(socket,firstStream);
 assert(!peer.closed && socket.readyState===1);
 assert.equal(level.textContent,'100%');
 assert(up.disabled);
 const deviceLevel=get('#deviceLevel');
 assert.match(html,/id="masterLabel">Master volume · All listeners/);
 assert.match(html,/id="volume"[^>]*aria-labelledby="masterLabel"/);
 assert(deviceLevel.hidden && !slider.disabled);
 down.click();assert.equal(pairing.message,'master:1:95');
 assert.equal(level.textContent,'95%');
 slider.value='43';slider.oninput();
 mixer('1:60:95'); // The PC changed the personal setting during a local drag.
 assert.equal(slider.value,'43');
 assert(!deviceLevel.hidden && deviceLevel.textContent.includes('60%'));
 assert.equal(context.initialGain(),'gain:60:');
 mixer('1:45:22'); // Another listener changes master before this page sends.
 assert.equal(slider.value,'43');
 assert.equal(context.initialGain(),'gain:45:');
 slider.value='32';slider.oninput();runTimer(50);
 assert.equal(pairing.message,'master:2:32');
 mixer('1:95:100');
 await socket.onmessage({data:'volume:95'});
 assert.equal(level.textContent,'32%');
 assert.equal(context.initialGain(),'gain:45:');
 const sent=pairing.messages.length;
 mixer('2:32:0');
 assert.equal(get('#status').textContent,'Master volume muted');
 assert(down.disabled && !up.disabled && !slider.disabled);
 mixer('2:0:65');
 assert.equal(get('#status').textContent,'This device is muted on the PC');
 assert.equal(context.initialGain(),'gain:0:');
 assert.equal(slider.value,'65');
 mixer('2:77:125');
 assert.equal(level.textContent,'125%');
 assert.equal(slider['aria-valuetext'],'125%');
 assert(up.disabled && !down.disabled && slider.value==='100');
 mixer('2:77:65'); // Desktop and remote edits keep this page's last ack.
 assert.equal(level.textContent,'65%');
 assert.equal(slider.value,'65');
 for(const invalid of ['1:21:20','3:45:82','2:101:100','2:12:256','2:-1:10','2:10:10:20']){
   mixer(invalid);
   assert.equal(slider.value,'65');
   assert.match(deviceLevel.textContent,/77%/);
 }
 assert.equal(pairing.messages.length,sent); // Incoming desktop events must never loop.
 slider.value='0';slider.onchange();assert.equal(pairing.message,'master:3:0');
 assert(down.disabled && !up.disabled);
 assert.equal(get('#status').textContent,'Master volume muted');
 up.click();assert.equal(pairing.message,'master:4:5');
 assert.equal(context.initialGain(),'gain:77:');
 slider.value='100';slider.onchange();
 assert.equal(pairing.message,'master:5:100');
 mixer('5:100:100');
 assert(deviceLevel.hidden);
 assert(!pairing.messages.some(m=>m.startsWith('level:')));
 assert(!socket.messages.some(m=>/^(volume|level|master|name):/.test(m)));
 assert.equal(get('#status').textContent,'Playing from Studio-PC');
 assert.equal(get('#toggle').textContent,'Stop Stream');
 assert(get('#presetHint').hidden && !get('#presets').disabled && !get('#transport').disabled);
 clock+=2;await heartbeat();
 assert(stats.hidden && stats.textContent.includes('WebRTC'));
 const live=socket;
 showStats.checked=true;showStats.onchange();
 assert(!stats.hidden && !get('#share').checked);
 showStats.checked=false;showStats.onchange();
 assert(stats.hidden && socket===live && !socket.messages.includes('diag:on'));
 const audio=get('audio');
 const activeTrack={};
 peer.ontrack({track:activeTrack,receiver:{}});
 let restarts=0;
 audio.play=async()=>{restarts++;audio.paused=false};
 audio.paused=true;audio.onpause();
 assert.equal(restarts,1);
 assert(!audio.paused && !audio.controls);
 audio.play=playElement;
 audio.onplaying();
 assert.equal(get('#status').textContent,'Playing from Studio-PC');
 await socket.onmessage({data:'v=0\r\n'});
 assert.equal(socket.message,'v=0\r\na=rtpmap:96 opus/48000/2\r\na=fmtp:96 minptime=10;useinbandfec=1;stereo=1\r\n');
 assert.equal(context.stereoAnswer('v=0\r\na=rtpmap:111 OPUS/48000/2\r\n'),'v=0\r\na=rtpmap:111 OPUS/48000/2\r\na=fmtp:111 stereo=1\r\n');
 session.type='auto';
 nowPlaying(track);image();
 assert(!panel.hidden && cover.src);
 mixer('5:41:100');
 slider.value='15';slider.oninput();
 get('#toggle').click();
 nowPlaying(track);image();
 assert.equal(card.metadata,null);
 assert.equal(card.playbackState,'none');
 assert(!handlers.size);
 assert(panel.hidden && !cover.src && !title.textContent && !progressTick);
 assert(!home.hidden);
 assert.equal(pairing.message,'master:6:15'); // Stop flushes the last unsent slider change.
 mixer('5:100:100');
 assert.equal(slider.value,'15');
 assert.equal(session.type,'auto');
 assert.equal(get('#status').textContent,'Paired with Studio-PC');
 assert.equal(pairing.readyState,1);
 pairBeat();assert.equal(pairing.message,'ping:2');
 pairing.onmessage({data:'pong:2'});
 assert(controls.hidden && playPause.disabled && firstStream.readyState===3);
 const countAfterStop=firstStream.messages.length;
 const pairCountAfterStop=pairing.messages.length;
 playPause.click();up.click();previous.click();
 assert.equal(firstStream.messages.length,countAfterStop);
 assert.equal(pairing.messages.length,pairCountAfterStop);
 assert(!get('#presetHint').hidden && !stats.textContent);
 get('#transport').value='adaptive';get('#transport').onchange();
 const guidance=get('#guidance');
 assert.match(guidance.textContent,/foreground/);
 get('#toggle').click();await socket.onopen();
 assert.equal(session.type,'playback');
 delete context.navigator.audioSession;
 assert.equal(socket.message,listen('gain:41:video:ima'));
 mixer('6:41:15');
 assert.equal(slider.value,'15');
 mixer('6:100:100');
 assert.equal(get('#musicNote').hidden,false);
 const block=new ArrayBuffer(24+512),header=new DataView(block);
 for(let i=0;i<150;i++){
   clock=i*505/48000;
   header.setUint32(0,Math.round(clock*1000),true);
   header.setUint32(8,i,true);
   header.setInt16(24,i<40?500:0,true);
   await socket.onmessage({data:block});
   if(i===30)assert.equal(get('#status').textContent,'Playing from Studio-PC');
   if(i===43)mixer('6:100:0');
   if(i===65){
     assert.equal(get('#status').textContent,'Master volume muted');
     mixer('6:0:45');
   }
   if(i===90){
     assert.equal(get('#status').textContent,'This device is muted on the PC');
     mixer('6:100:100');
   }
 }
 assert.equal(get('#status').textContent,'Connected · Studio-PC is sending silence');
 assert(!controls.hidden);
 assert(companion.playing && companion.loop);
 const silence=Buffer.from(companion.src.split(',')[1],'base64');
 assert.equal(silence.readUInt32LE(40),64000);
 assert.equal(silence.length,64044);
 assert(silence.subarray(44).every(sample=>sample===128));
 assert.equal(card.position.duration,Infinity);
 assert.equal(card.metadata.title,'AnySpeaker');
 assert.equal(card.metadata.artwork[0].src,icon);
 context.document.hidden=true;listeners.visibilitychange();
 assert.equal(socket.message,'media:status');
 nowPlaying(track);image();
 cover.onload();
 assert.equal(card.metadata.artwork[0].src,cover.src);
 assert.equal(card.metadata.title,track.title);
 context.document.hidden=false;listeners.visibilitychange();
 assert(!panel.hidden && !timeline.hidden && cover.src);
 await media(playing);playPause.click();
 oldNext(); // A stale hardware action cannot affect the new stream.
 assert.equal(socket.message,'media:pause');
 assert.equal(get('#toggle').textContent,'Stop Stream');
 socket.onclose({code:1006});
 assert(!companion.playing && !companion.src && companion.loaded);
 assert(!card.metadata && !card.position && !handlers.size);
 delete context.navigator.mediaSession;
 delete context.navigator.userAgent;
 delete context.Audio;
 console.log('Lock-screen artwork, app fallback, controls, privacy and Android audio cleanup passed');
 assert(panel.hidden && !cover.src && !title.textContent && !progressTick);
 runTimer(400);socket.onopen();assert.equal(socket.message,listen('resume:video:ima'));
 socket.onclose({code:4001});assert.equal(timers.size,0);
 fetchMode='wait';
 get('#codec').value='music';
 get('#toggle').click();
 const cancelled=socket,loading=socket.onopen();
 consent(true);consent(false); // Diagnostics must never precede the listen request.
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
   assert.equal(socket.message,listen(wire));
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
 assert.equal(socket.message,listen('eq:video:music'));
 socket.onclose({code:1006});runTimer(400);await socket.onopen();
 assert.equal(socket.message,listen('resume:eq:video:music'));
 get('#eq').checked=false;get('#eq').onchange();
 assert.equal(socket.readyState,3);
 runTimer(100);await socket.onopen();
 assert.equal(socket.message,listen('resume:video:music'));
 consent(true);
 choose('music');choose('smooth');
 context.navigator.audioSession={type:'auto'};
 choose('auto');
 assert.equal(context.navigator.audioSession.type,'playback');
 delete context.navigator.audioSession;
 assert.equal(get('#toggle').textContent,'Cancel');
 assert.equal(timers.size,1);
 runTimer(100);await socket.onopen();
 assert.deepEqual(socket.messages,[listen('resume:rtc256'),'diag:on']);
 peer.change('connected');
 assert.equal(get('#status').textContent,'Playing from Studio-PC');
 assert(get('#presetHint').hidden && stats.hidden);
 consent(false);
 get('#opus').value='rtc320';get('#opus').onchange();
 runTimer(100);await socket.onopen();
 assert.equal(socket.message,listen('resume:rtc320'));
 get('#transport').value='adaptive';get('#transport').onchange();
 get('#codec').value='pcm';get('#codec').onchange();
 get('#buffer').value='125';get('#buffer').onchange();
 runTimer(100);await socket.onopen();
 assert.equal(socket.message,listen('resume:pcm'));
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
 // Safari can deliver a pause and then a play action when the screen locks
 // and unlocks. Video must keep its Web Audio output and only publish metadata.
 context.navigator.userAgent='Mozilla/5.0 (iPhone; CPU iPhone OS 18_0 like Mac OS X) AppleWebKit/605.1.15 Version/18.0 Mobile Safari/604.1';
 const writes=[],safariActions=new Map();
 context.navigator.audioSession={type:'auto'};
 const safari=context.navigator.mediaSession={
   set playbackState(state){writes.push(state)},
   setActionHandler(action,fn){writes.push(action);safariActions.set(action,fn)},
   setPositionState(){writes.push('position')}
 };
 get('#toggle').click();await socket.onopen();
 const videoSocket=socket,videoOutputs=outputs;
 assert.equal(videoSocket.message,listen('video:music'));
 assert.equal(context.navigator.audioSession.type,'playback');
 const videoData=new ArrayBuffer(24+240),videoHeader=new DataView(videoData);
 new Uint8Array(videoData,24).set([0xf4,0xff,0xfe]);
 let beforeLock;
 for(let seq=0;seq<320;seq++){
   clock=seq/100;
   videoHeader.setUint32(0,seq*10,true);
   videoHeader.setUint32(8,seq,true);
   await videoSocket.onmessage({data:videoData});
   if(seq===10){
     await media(playing);
     nowPlaying(track);image();cover.onload();
     assert.equal(safari.metadata.artwork[0].src,cover.src);
     beforeLock=playedFrames;
     videoSocket.messages.length=0;
     context.document.hidden=true;listeners.visibilitychange();
     safariActions.get('pause')?.();
     assert(!videoSocket.messages.includes('media:pause'),'Screen lock paused the PC player');
   }
   if(seq===200){
     await heartbeat();
     nowPlaying(replacement);
     assert.equal(safari.metadata.title,replacement.title);
   }
 }
 assert(playedFrames-beforeLock>300*480);
 assert(!videoSocket.messages.some(m=>m.startsWith('media:')));
 context.document.hidden=false;listeners.visibilitychange();
 safariActions.get('play')?.();
 assert.equal(videoSocket.message,'media:status');
 assert(socket===videoSocket && socket.readyState===1 && outputs===videoOutputs);
 get('#toggle').click();
 assert.equal(safari.metadata,null);
 assert.deepEqual(writes,[]);
 delete context.navigator.mediaSession;
 delete context.navigator.audioSession;
 delete context.navigator.userAgent;
 console.log('Video keeps its Web Audio output across a simulated iPhone lock with metadata only');
 for(const mode of ['music','ima','pcm24','flac','pcm']){
   clock=0;startTimes=[];playedFrames=0;
   get('#codec').value=mode;get('#toggle').click();await socket.onopen();
   assert.equal(socket.message,listen('video:'+mode));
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
   clock=0;startTimes=[];playedFrames=0;
   get('#codec').value=mode;get('#toggle').click();socket.onopen();assert.equal(socket.message,listen(mode));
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
     if(i===0)assert.equal(get('#toggle').textContent,'Stop Stream');
   }
   assert(Math.abs(playedFrames-600*n)<1200);
   for(let i=1;i<startTimes.length;i++)assert(Math.abs(startTimes[i].t-startTimes[i-1].end)<1e-8);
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
 runTimer(400);socket.onopen();assert.equal(socket.message,listen('resume:pcm'));
 socket.onclose({code:4001});
 assert.equal(timers.size,0);
 assert.equal(get('#toggle').textContent,'Play');
 assert.match(get('#status').textContent,/Stopped on PC/);
 get('#toggle').click();socket.onopen();assert.equal(socket.message,listen('pcm'));
 await socket.onmessage({data:'stopped'});
 assert.equal(socket.readyState,3);
 assert.equal(timers.size,0);
 assert.equal(get('#toggle').textContent,'Play');

 get('#transport').value='rtc';get('#transport').onchange();
 assert(get('#codec').parentElement.hidden && !get('#opus').parentElement.hidden);
 assert.equal(get('#opus').value,'rtc256');
 for(const [mode,rate] of [['rtc','128'],['rtc320','320'],['rtc256','256']]){
   get('#opus').value=mode;
   get('#toggle').click();socket.onopen();assert.equal(socket.message,listen(mode));
   assert.equal(get('#toggle').textContent,'Cancel');
   peer.change('connected');await heartbeat();
   assert.equal(get('#toggle').textContent,'Stop Stream');
   assert.match(get('#stats').textContent,new RegExp('WebRTC · Opus · '+rate+' kbps target'));
   if(mode==='rtc320'){
     mixer('6:58:100');
     slider.value='0';slider.oninput();
   }
   if(mode==='rtc256')mixer('8:0:100');
   socket.onclose({code:1006});runTimer(400);socket.onopen();
   const gain=mode==='rtc320'?'gain:58:':mode==='rtc256'?'gain:0:':'';
   assert.equal(socket.message,listen('resume:'+gain+mode));
   if(mode==='rtc320'){
     peer.change('connected');
     assert.equal(pairing.message,'master:7:0');
     assert.equal(level.textContent,'0%');
     assert.equal(get('#status').textContent,'Master volume muted');
     slider.value='100';slider.onchange();
     assert.equal(pairing.message,'master:8:100');
     mixer('8:100:100');
   }
   if(mode==='rtc256'){
     peer.change('connected');
     assert.equal(level.textContent,'100%');
     assert.equal(get('#status').textContent,'This device is muted on the PC');
     mixer('8:100:100');
   }
   get('#toggle').click();
 }
 get('#toggle').click();socket.onopen();
 await socket.onmessage({data:'stopped'});
 assert(peer.closed);assert.equal(timers.size,0);
 assert.equal(get('#toggle').textContent,'Play');
 console.log('Desktop stop, retry suppression and manual restart passed');
 console.log('Remote media keys, shared master volume, muted reconnects and Stop Stream passed');
 get('#toggle').click();socket.onopen();assert.equal(socket.message,listen('rtc256'));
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
 runTimer(400);socket.onopen();assert.equal(socket.message,'diag:on');peer.change('connected');
 peer.change('disconnected');runTimer(4000);assert(peer.closed);
 runTimer(1500);socket.onopen();peer.change('failed');
 assert.equal(get('#transport').value,'adaptive');
 assert(!get('#codec').parentElement.hidden && get('#opus').parentElement.hidden);
 assert.equal(get('#toggle').textContent,'Cancel');
 runTimer(100);await socket.onopen();
 assert.deepEqual(socket.messages,[listen('resume:pcm'),'diag:on']);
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
 assert.equal(type,'playback');
 audio.paused=false;
 socket.onclose({code:1006});runTimer(400);
 assert.equal(type,'playback');
 await socket.onopen();
 type='auto';peer.ontrack({track:{},receiver:{}});
 assert.equal(type,'playback');
 get('#toggle').click();
 type='auto';hidePage(true);hidePage(false);
 assert.equal(type,'auto');
 assert.equal(timers.size,0);
 context.navigator.audioSession={set type(value){throw Error('session unavailable')}};
 context.navigator.mediaSession={
   set metadata(value){throw Error('metadata unavailable')},
   set playbackState(value){throw Error('state unavailable')},
   setActionHandler(){throw Error('action unavailable')}
 };
 await startRTC();
 peer.ontrack({track:{},receiver:{}});
 peer.change('connected');
 hidePage(true);hidePage(false);
 assert.equal(get('#status').textContent,'Playing from Studio-PC');
 get('#toggle').click();
 delete context.navigator.audioSession;
 delete context.navigator.mediaSession;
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
 runTimer(1800);
 assert(peer.closed);
 get('#toggle').click();
 assert.equal(timers.size,0);
 await startRTC();
 await socket.onmessage({data:'Error: Device already streaming.'});
 assert.equal(timers.size,0);
 assert.equal(get('#transport').value,'rtc');
 // Preserve the negotiated payload type and ICE credentials for a shared UDP port.
 await startRTC();
 const offer='v=0\r\nm=audio 9 UDP/TLS/RTP/SAVPF 111\r\na=rtpmap:111 opus/48000/2\r\n'+
    'a=ice-ufrag:peerA\r\na=candidate:1 1 udp 1 192.0.2.1 8090 typ host\r\na=sendonly\r\n';
 const answer='v=0\r\nm=audio 9 UDP/TLS/RTP/SAVPF 111\r\na=rtpmap:111 opus/48000/2\r\n'+
    'a=fmtp:111 minptime=10;useinbandfec=1\r\na=ice-ufrag:browserA\r\na=recvonly\r\n';
 peer.setRemoteDescription=async description=>{peer.offer=description.sdp};
 peer.createAnswer=async()=>({type:'answer',sdp:answer});
 await socket.onmessage({data:offer});
 assert.equal(peer.offer,offer);
 const stereo=answer.replace('useinbandfec=1','useinbandfec=1;stereo=1');
 assert.equal(socket.message,stereo);
 // The phone may emit candidates before setLocalDescription resolves,
 // then wait on unrelated interfaces or omit a host from the SDP.
 const host='candidate:1 1 UDP 123 phone.local 49500 typ host';
 const other='candidate:2 1 udp 456 192.168.0.2 49501 typ host';
 const emit=(candidate,fields={})=>peer.onicecandidate({candidate:{candidate,...fields}});
 const settleIce=()=>new Promise(resolve=>setImmediate(resolve));
 const iceDone=()=>{
   assert.equal(peer.onicecandidate,null);
   assert.equal(peer.onicegatheringstatechange,null);
   assert(![...timers.values()].some(ms=>ms===75 || ms===1000));
 };
 peer.iceGatheringState='gathering';
 peer.setLocalDescription=async description=>{
   emit(host,{usernameFragment:'browserA'});
   peer.localDescription={sdp:description.sdp+'a='+other+'\r\na=end-of-candidates\r\n'};
 };
 const beforeIce=socket.messages.length;
 const gathering=socket.onmessage({data:offer});
 await settleIce();
 emit(other+' generation 0'); // The same endpoint is already in localDescription.
 emit(host);
 assert.equal(socket.messages.length,beforeIce);
 runTimer(75);await gathering;
 assert.equal(socket.message,stereo+'a='+other+'\r\na='+host+'\r\na=end-of-candidates\r\n');
 assert.equal(socket.messages.length,beforeIce+1);
 iceDone();

 peer.setLocalDescription=async description=>{peer.localDescription=description};
 const noHosts=socket.onmessage({data:offer});
 await settleIce();
 for(const line of [host.replace('UDP','tcp'),host.replace('1 UDP','2 UDP'),
     host.replace('49500','0'),host.replace('host','srflx'),host.replace('phone.local','::1'),
     host+' ufrag old',host+'\r\na=sendrecv'])emit(line);
 emit(host,{usernameFragment:'old'});
 emit(host,{sdpMLineIndex:1});
 assert(![...timers.values()].includes(75));
 runTimer(1000);await noHosts;
 assert.equal(socket.message,stereo);
 iceDone();

 const completed=socket.onmessage({data:offer});
 await settleIce();
 emit(host);emit(other);emit(other);
 assert([...timers.values()].includes(75)); // Events alone are enough to send early.
 peer.iceGatheringState='complete';
 peer.onicegatheringstatechange();
 await completed;
 assert.equal(socket.message,stereo+'a='+host+'\r\na='+other+'\r\n');
 iceDone();

 // Resync keeps the same socket. A late rejection from the old peer
 // must not make the new peer fall back to Adaptive.
 const obsolete={async setRemoteDescription(){throw Error('replaced')}};
 await context.answerOffer(obsolete,offer,socket,{});
 peer.iceGatheringState='gathering';
 const cancelledIce=socket.onmessage({data:offer});
 await settleIce();
 emit(host);
 const sentBeforeStop=socket.messages.length;
 get('#toggle').click();
 iceDone();
 await cancelledIce;
 assert.equal(socket.messages.length,sentBeforeStop);
 console.log('WebRTC event-only candidates, early answers, bounded gathering and cancellation passed');
 // A browser can suspend Web Audio during a switch. Retry without another button.
 const AudioContext=context.window.AudioContext;
 context.window.AudioContext=class extends AudioContext {
   state='suspended';
   async resume(){
     if(!this.onstatechange)return; // The initial automatic resume is blocked.
     this.state='running';this.onstatechange();
   }
 };
 await startRTC();
 // Failed negotiation on this device can still fall back without losing its pairing.
 peer.change('failed');
 assert(peer.closed && pairing.readyState===1);
 assert.equal(get('#status').textContent,'Connecting…');
 assert.equal(get('#transport').value,'adaptive');
 runTimer(100);await socket.onopen();
 assert.equal(socket.message,listen('resume:pcm'));
 assert(!get('audio').controls && ![...timers.values()].includes(1500));
 assert.equal(pairing.readyState,1);
 context.window.AudioContext=AudioContext;
 get('#toggle').click();
 assert.equal(get('#status').textContent,'Paired with Studio-PC');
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
 runTimer(100);await socket.onopen();
 assert.equal(socket.message,listen('resume:eq:video:music'));
 assert.equal(get('#transport').value,'adaptive');
 get('#toggle').click();
 context.RTCPeerConnection=undefined;
 await startRTC();
 assert.equal(socket.message,listen('eq:video:music'));
 assert.equal(get('#transport').value,'adaptive');
 get('#settings').click();name.value='Study';get('#done').click();
 assert.equal(pairing.message,'name:Study');
 const stale=pairing.onmessage;
 context.window.onpagehide();
 assert.equal(name.value,'');
 assert.equal(get('#share').checked,false);
 assert.equal(pairing.readyState,3);
 assert.equal(socket.readyState,3);
 assert.equal(pairBeat,null);
 // Back/forward cache restores the page, never the stream or previous token.
 context.window.onpageshow({persisted:true});
 const restored=socket;
 assert.notEqual(restored,pairing);
 restored.onopen();assert.equal(restored.message,'pair');
 get('#toggle').click();
 assert.equal(get('#toggle').textContent,'Cancel');
 get('#toggle').click();
 token='f'.repeat(32);
 restored.onmessage({data:'paired:'+token});
 assert.deepEqual(restored.messages,['pair','theme','mixer','now','reconnect','name:']);
 restored.onmessage({data:'mix:0:100:100'});
 restored.onmessage({data:'named:Device 2'});
 stale({data:'mix:0:1:50'});
 stale({data:'named:Study'});
 assert.equal(slider.value,'100');
 assert.equal(name.value,'Device 2');
 restored.onmessage({data:'accent:#4444aa'});
 stale({data:'accent:#ffccdd'});
 assert.equal(colours.get('--desktop-fill'),'#4444aa');
 assert.equal(restored,socket);
 assert.equal(get('#toggle').textContent,'Play');
 assert.equal(get('#status').textContent,'Paired with Studio-PC');
 stale({data:'paired:'+'b'.repeat(32)});
 get('#toggle').click();await socket.onopen();
 assert.equal(socket.message,listen('eq:video:music'));
 clock+=2;pairBeat();
 clock+=2;pairBeat();
 restored.onmessage({data:'pong:1'});
 clock+=5;pairBeat();
 assert.equal(restored.readyState,1);
 clock+=4;pairBeat();
 assert.equal(restored.readyState,3);
 assert.equal(socket.readyState,3);
 assert.equal(timers.size,0);
 assert.match(get('#status').textContent,/Disconnected/);
 const beforePlay=outputs;
 name.value='Reading room';
 get('#toggle').click();
 assert.equal(outputs,beforePlay+1); // Unlock Web Audio in the original gesture.
 const fresh=socket;fresh.onopen();
 assert.deepEqual(fresh.messages,['pair']);
 token='9'.repeat(32);
 fresh.onmessage({data:'paired:'+token});
 assert.deepEqual(fresh.messages,['pair','theme','mixer','now','reconnect','name:Reading room']);
 assert.equal(socket,fresh);
 fresh.onmessage({data:'mix:0:44:75'});
 assert.notEqual(socket,fresh); // Start only after the pending Play tap is paired.
 assert.equal(outputs,beforePlay+1);
 await socket.onopen();
 assert.equal(socket.message,listen('gain:44:eq:video:music'));
 await socket.onmessage({data:'Error: Pairing expired.'});
 assert.equal(fresh.readyState,3);
 assert.equal(socket.readyState,3);
 assert.equal(timers.size,0);
 get('#toggle').click();socket.onopen();
 socket.onmessage({data:'Error: All device slots are in use.'});
 assert.equal(socket.readyState,3);
 assert.equal(pairBeat,null);
 assert.match(get('#status').textContent,/device slots/);
 assert.equal(get('#toggle').textContent,'Play');
 // Losing the pairing while retrying a stream cancels the retry.
 get('#toggle').click();
 const retry=socket;retry.onopen();
 retry.onmessage({data:'paired:'+token});
 assert.deepEqual(retry.messages,['pair','theme','mixer','now','reconnect','name:']);
 name.value='Bedroom';
 retry.onmessage({data:'named:Device 3'});
 assert.equal(name.value,'Bedroom'); // The reply arrived mid-edit.
 name.onchange();
 assert.equal(retry.message,'name:Bedroom');
 retry.onmessage({data:'named:Bedroom'});
 // A delayed initial snapshot cannot block playback or pair heartbeats.
 pairBeat();assert.equal(retry.message,'ping:1');
 retry.onmessage({data:'pong:1'});
 runTimer(1200);
 await socket.onopen();
 assert.equal(socket.message,listen('eq:video:music'));
 assert(slider.disabled);
 retry.onmessage({data:'mix:0:100:100'});
 assert(!slider.disabled);
 socket.onclose({code:1006});
 assert.equal(get('#toggle').textContent,'Cancel');
 retry.onclose({code:1006});
 assert.equal(pairBeat,null);
 assert.equal(timers.size,0);
 assert.equal(get('#toggle').textContent,'Play');
 assert.match(get('#status').textContent,/Disconnected/);
 console.log('Idle pairing, negotiated Opus payloads, token expiry and fresh pairing passed');
 // Either socket can deliver the PC disconnect first. Only a new Play tap
 // should create a fresh pairing, even during a pending playback retry.
 get('#codec').value='ima';
 let delayedClose;
 for(const [index,phase] of ['stream first','pair first','retry','idle'].entries()){
   get('#toggle').click();
   const page=socket;
   page.onopen();
   assert.deepEqual(page.messages,['pair']);
   token=String(index).repeat(32);
   page.onmessage({data:'paired:'+token});
   page.onmessage({data:'mix:0:45:100'});
   delayedClose?.({code:4002});
   await socket.onopen();
   assert.equal(socket.message,listen('gain:45:eq:video:ima'));
   await socket.onmessage({data:block});
   assert(!controls.hidden);
   name.value='Kitchen';name.onchange();
   if(phase==='idle' || phase==='retry'){
     socket.onclose({code:phase==='idle'?4001:1006});
     assert.equal(page.readyState,1);
     assert.equal(get('#toggle').textContent,phase==='idle'?'Play':'Cancel');
   }
   const streamFirst=phase==='stream first';
   delayedClose=(streamFirst?page:socket).onclose;
   (streamFirst?socket:page).onclose({code:4002});
   assert.equal(socket.readyState,3);
   assert.equal(page.readyState,3);
   assert.equal(pairBeat,null);
   assert.equal(timers.size,0);
   assert.equal(name.value,'');
   assert(controls.hidden && slider.disabled);
   assert.equal(slider.value,'100');
   assert.equal(get('#toggle').textContent,'Play');
   assert.match(get('#status').textContent,/Disconnected by PC.*Play to pair again/);
 }
 console.log('PC disconnect while idle, streaming or retrying and manual re-pairing passed');
 console.log('Device names, two-way master volume, personal levels, late mixer replies and Stop Stream passed');
 console.log('Shared now playing, inline artwork, partial tracks, progress, seeking and privacy clearing passed');
 console.log('Light and dark accent contrast, live updates and stale pairing isolation passed');
 console.log('Diagnostics opt-in, opt-out, reconnect, fresh counters and async cancellation passed');
 console.log('WebRTC jitter buffer, stalled media, disconnect grace, retries and fallback passed');
}
async function startupTests(){
 const audio=get('audio'),toggle=get('#toggle');
 const tick=()=>new Promise(resolve=>setImmediate(resolve));
 function fresh({play=async()=>{},hidden=false,adaptive=false,Audio=context.window.AudioContext}={}){
   audio.play=play;
   get('#transport').value=adaptive?'adaptive':'rtc';
   get('#codec').value='pcm';
   get('#buffer').value='125';
   get('#opus').value='rtc256';
   get('#options').open=false;
   const page={...context,window:{AudioContext:Audio},document:{...context.document,hidden},
     RTCPeerConnection:rtcConstructor};
   vm.runInNewContext(js,page);
   const pairing=socket;
   pairing.onopen();
   pairing.onmessage({data:'paired:'+token});
   pairing.onmessage({data:'named:Device 4'});
   const ready=()=>pairing.onmessage({data:'mix:0:33:100'});
   return {pairing,ready,page,close:()=>{page.window.onpagehide();assert(!timers.size)}};
 }
 const automatic=fresh();
 automatic.ready();
 await tick();
 await socket.onopen();
 assert.equal(socket.message,listen('resume:gain:33:rtc256'));
 assert.equal(peer.config.bundlePolicy,'max-bundle');
 assert.equal(peer.config.iceServers.length,0);
 const fallback=get('#fallback'),rtcNote=get('#rtcNote');
 assert.match(html,/id="fallback" role="status" hidden/);
 assert(fallback.hidden);
 const waiting={offer:true};
 assert.match(context.setupTimeout(peer,waiting).detail,/browser reply/);
 waiting.answered=true;
 assert.match(context.setupTimeout(peer,waiting).detail,/no local UDP address/);
 waiting.udpHost=true;
 assert.match(context.setupTimeout(peer,waiting).detail,/network path/);
 const securing=context.setupTimeout({iceConnectionState:'connected'},waiting);
 assert.match(securing.detail,/securing/);
 assert(!securing.network);
 const clip=Buffer.from(audio.src.split(',')[1],'base64');
 assert(!audio.loop && clip.length===28044);
 assert.equal(clip.readUInt32LE(40),clip.length-44);
 assert(clip.subarray(44).every(value=>value===128));
 const first=socket;
 first.onclose({code:4001});
 automatic.ready();
 assert.equal(toggle.textContent,'Play');
 assert.equal(socket,first); // No second automatic attempt after PC Stop.
 automatic.close();
 assert(!audio.loop && !audio.src);

 // Safari can suspend every new AudioContext made outside the initial tap.
 // A stalled handshake and a socket close racing the retry must keep the
 // first, unlocked output, the mixer gain, and the paired page.
 let inTap=false,opened=0,closed=0;
 class GestureAudio extends context.window.AudioContext {
   constructor(){super();opened++;this.state=inTap?'running':'suspended'}
   close(){closed++;this.state='closed'}
 }
 const slow=fresh({Audio:GestureAudio});
 inTap=true;
 toggle.click();
 inTap=false;
 assert.equal(opened,1);
 slow.ready();
 await socket.onopen();
 const negotiating=socket;
 assert.equal(negotiating.message,listen('gain:33:rtc256'));
 peer.change('disconnected');
 assert.equal(get('#status').textContent,'Connecting…');
 runTimer(1800);
 assert(peer.closed && !audio.loop && !audio.src);
 assert.equal(negotiating.readyState,3);
 assert.equal(get('#status').textContent,'Connecting…');
 assert.equal(toggle.textContent,'Cancel');
 assert.match(rtcNote.textContent,/timed out waiting for the PC offer/);
 assert(!negotiating.messages.includes('rtc:timeout'));
 assert(!fallback.hidden);
 assert.equal(fallback.textContent,'Using Adaptive. WebRTC timed out.');
 for(const error of ['Device already streaming.', 'Restoring PC audio.', null]){
   runTimer(error==='Device already streaming.'?100:150);
   await socket.onopen();
   assert.equal(socket.message,listen('resume:gain:33:pcm'));
   if(error)await socket.onmessage({data:'Error: '+error});
 }
 assert.equal(opened,1);
 assert.equal(closed,0);
 assert.equal(slow.pairing.readyState,1);
 await socket.onmessage({data:new ArrayBuffer(20+4096)});
 assert.equal(toggle.textContent,'Stop Stream');
 assert(!fallback.hidden && fallback.textContent.includes('WebRTC timed out'));
 toggle.click();
 assert(fallback.hidden && rtcNote.hidden);
 assert.equal(closed,1);
 slow.close();
 console.log('One tap survives slow ICE, an early disconnect and a late PC socket close');

 // Keep the reason visible without opening Settings or enabling stats.
 // A network timeout alone cannot tell us whether a firewall is involved.
 for(const failure of ['timeout','failed','pc']){
   const test=fresh();
   test.ready();await tick();await socket.onopen();
   await socket.onmessage({data:'v=0\r\n'});
   if(failure==='timeout')runTimer(1800);
   if(failure==='failed')peer.change('failed');
   if(failure==='pc')await socket.onmessage({data:'Error: WebRTC timed out. Select Adaptive.'});
   assert.deepEqual(socket.messages.filter(m=>m.startsWith('rtc:')),
     failure==='failed'?[]:['rtc:timeout']);
   assert(!test.pairing.messages.includes('rtc:timeout'));
   runTimer(100);await socket.onopen();
   assert.equal(socket.message,listen('resume:gain:33:pcm'));
   await socket.onmessage({data:new ArrayBuffer(20+4096)});
   assert.equal(toggle.textContent,'Stop Stream');
   assert(!socket.messages.includes('rtc:timeout'));
   assert(!fallback.hidden && !rtcNote.hidden);
   assert.match(fallback.textContent,/Using Adaptive\. WebRTC (timed out|could not connect)\./);
   assert.match(fallback.textContent,/UDP 8090.*Settings → Set up firewall on your PC/);
   assert.doesNotMatch(fallback.textContent.replace('Set up firewall',''),/firewall|blocked|v=0|candidate:/i);
   if(failure!=='failed')assert.match(rtcNote.textContent,/no local UDP address/);
   assert.equal(test.pairing.readyState,1);
   if(failure==='timeout'){
     get('#auto').checked=true;get('#auto').onchange();
     assert(fallback.hidden && !rtcNote.textContent.includes('timed out'));
   }else{
     socket.onclose({code:4001});
     assert(fallback.hidden && rtcNote.hidden);
   }
   test.close();
 }
 console.log('Adaptive fallback reason, conditional UDP help, preset change and PC Stop passed');

 for(const stage of ['securing','hidden','manual']){
   const test=fresh();
   test.ready();await tick();await socket.onopen();
   await socket.onmessage({data:'v=0\r\n'});
   if(stage==='securing')peer.iceConnectionState='connected';
   if(stage==='hidden')test.page.document.hidden=true;
   if(stage==='manual'){
     get('#video').checked=true;get('#video').onchange();
   }else runTimer(1800);
   assert(!socket.messages.includes('rtc:timeout'));
   test.close();
 }

 const background=fresh({hidden:true});
 background.ready();
 await tick();
 assert.equal(socket,background.pairing);
 background.close();

 const cancelled=fresh();
 toggle.click();toggle.click();
 cancelled.ready();
 await tick();
 assert.equal(socket,cancelled.pairing);
 assert.equal(toggle.textContent,'Play');
 cancelled.close();

 let allow;
 const pending=fresh({play:()=>new Promise(resolve=>{allow=resolve})});
 pending.ready();
 audio.play=async()=>{};
 toggle.click();
 await socket.onopen();
 const manual=socket;
 assert.equal(manual.message,listen('gain:33:rtc256'));
 allow();
 await tick();
 assert.equal(socket,manual);
 assert.equal(manual.readyState,1);
 let reject;
 audio.play=()=>new Promise((_,fail)=>{reject=fail});
 peer.ontrack({track:{},receiver:{}});
 audio.play=async()=>{};
 peer.ontrack({track:{},receiver:{}});
 audio.paused=true;
 reject(Error('replaced'));
 await tick();
 assert.equal(manual.readyState,1);
 audio.play=async()=>{throw Error('permission denied')};
 peer.ontrack({track:{},receiver:{}});
 await tick();
 assert.equal(manual.readyState,3);
 assert.equal(pending.pairing.readyState,1);
 assert.equal(toggle.textContent,'Play');
 assert(!audio.controls);
 pending.close();

 // Some phones accept the silent WAV during a tap but require another
 // gesture with the *incoming stream* already attached to the element.
 const blocked=async()=>{throw new DOMException('Tap required','NotAllowedError')};
 for(const action of ['play','automatic','timeout','stop','replace','pending']){
   const page=action==='automatic'?fresh():fresh({play:blocked});
   page.ready();
   await tick();
   if(action!=='automatic'){
     assert.equal(socket,page.pairing);
     audio.play=async()=>{};
     toggle.click();
   }
   await socket.onopen();
   const streamSocket=socket, active=peer;
   audio.paused=true;
   audio.play=blocked;
   if(action==='timeout')peer.change('connected');
   const track={};
   peer.ontrack({track,receiver:{}});
   assert(!audio.loop && audio.src && audio.srcObject);
   const stream=audio.srcObject;
   await tick();
   assert.equal(streamSocket.readyState,1);
   if(action!=='timeout')peer.change('connected');
   peer.change('disconnected');
   peer.change('connected');
   assert.equal(toggle.textContent,'Play');
   assert.match(get('#status').textContent,/Tap Play/);
   if(action==='play'||action==='automatic'){
     audio.play=async()=>{audio.paused=false};
     toggle.click();
     assert.equal(audio.paused,false);
     assert.equal(audio.srcObject,stream);
     assert.equal(peer,active);
     assert.equal(socket,streamSocket);
     await tick();
     assert.equal(toggle.textContent,'Stop Stream');
     assert.equal(get('#status').textContent,'Playing from Studio-PC');
     toggle.click();
   }else if(action==='replace'){
     audio.play=async()=>{audio.paused=false};
     peer.ontrack({track:{},receiver:{}});
     track.onended();
     await tick();
     assert.equal(toggle.textContent,'Stop Stream');
     assert(!active.closed);
     toggle.click();
   }else if(action==='pending'){
     audio.play=()=>new Promise(()=>{});
     toggle.click();
     assert.equal(toggle.textContent,'Cancel');
     runTimer(8000);
   }else if(action==='timeout')runTimer(8000);
   else await socket.onmessage({data:'stopped'});
   assert(active.closed && streamSocket.readyState===3);
   assert.equal(page.pairing.readyState,1);
   assert.equal(toggle.textContent,'Play');
   assert(!timers.size);
   page.close();
 }
 console.log('WebRTC permission retry on the attached track, timeout and PC Stop passed');

 const adapted=fresh({adaptive:true});
 adapted.ready();
 await socket.onopen();
 assert.equal(socket.message,listen('resume:gain:33:pcm'));
 adapted.close();

 let paused;
 const suspended=fresh({adaptive:true,Audio:class extends context.window.AudioContext {
   constructor(){super();paused=this}
   state='suspended';
   resume(){return new Promise(()=>{})}
 }});
 suspended.ready();
 const late=paused.onstatechange;
 runTimer(1500);
 paused.state='running';late();
 assert.equal(socket,suspended.pairing);
 assert.equal(toggle.textContent,'Play');
 suspended.close();
 console.log('Autoplay, blocked output, explicit stops, cancelled startup and stale media callbacks passed');

 // Only the in-memory ticket can restore an interrupted pairing. A Stop,
 // manual cancellation, expired ticket or hidden page must end the retry.
 const ticket='a'.repeat(32),rotated='c'.repeat(32),rejoined='b'.repeat(32);
 for(const action of ['join','cancel','expired','timeout','hidden','stop','idle','heartbeat','clean-expiry','audio-first']){
   const p=fresh({adaptive:true});
   p.pairing.onmessage({data:'reconnect:'+ticket});
   p.ready();
   await socket.onopen();
   const stream=socket,unlocked=outputs;
   const stale=p.pairing.onmessage;
   if(action==='stop')stream.onclose({code:4001});
   if(action==='idle')toggle.click();
   if(action==='join')stream.onclose({code:1006});
   if(action==='heartbeat'){clock+=10;pairBeat()}
   else if(action==='audio-first')await stream.onmessage({data:'Error: Pairing expired.'});
   else p.pairing.onclose({code:action==='clean-expiry'?1000:1006});
   assert.equal(stream.readyState,3);
   if(action==='stop'||action==='idle'){
     assert.equal(toggle.textContent,'Play');
     assert(!timers.size);
     p.close();
     continue;
   }
   assert.equal(toggle.textContent,'Cancel');
   if(action==='join')p.page.window.ononline();
   else runTimer(1000);
   socket.onopen();
   assert.deepEqual(socket.messages,['rejoin:'+ticket]);
   if(action==='join'){
     socket.onmessage({data:'Error: Device already streaming.'});
     runTimer(1000);
     const pairing=socket;
     pairing.onopen();
     pairing.onmessage({data:'paired:'+rejoined});
     assert.deepEqual(pairing.messages,['rejoin:'+ticket,'theme','mixer','now','reconnect']);
     assert.equal(get('#deviceName').value,'Device 4');
     stale({data:'mix:0:2:15'});
     assert.equal(pairing,socket);
     pairing.onmessage({data:'reconnect:'+rotated});
     pairing.onmessage({data:'mix:0:21:85'});
     await socket.onopen();
     assert.equal(socket.message,'listen:'+rejoined+':resume:gain:21:pcm');
     assert.equal(outputs,unlocked);
     pairing.onclose({code:1006});
     runTimer(1000);
     socket.onopen();
     assert.deepEqual(socket.messages,['rejoin:'+rotated]);
     socket.onclose({code:4002});
   }else if(action==='expired')socket.onmessage({data:'Error: Pairing expired.'});
   else if(action==='timeout')runTimer(20000);
   else if(action==='hidden'){p.page.document.hidden=true;listeners.visibilitychange()}
   else toggle.click();
   p.page.window.ononline();
   assert(!timers.size);
   assert.equal(toggle.textContent,'Play');
   assert.equal(socket.readyState,3);
   assert(!socket.messages.includes('pair'));
   p.close();
 }
 console.log('Bounded Wi-Fi rejoin, ticket rotation, stale sockets, Cancel and PC Stop passed');

 const synchronised=fresh({adaptive:true}),sync=get('#syncDevices'),trim=get('#trim');
 synchronised.ready();
 await socket.onopen();
 const outputCount=outputs;
 trim.value='5';
 get('#eq').checked=true;
 sync.checked=true;sync.onchange();
 assert(get('#transport').disabled && get('#codec').disabled && get('#buffer').disabled);
 assert.equal(get('#buffer').value,'250');
 runTimer(100);await socket.onopen();
 assert.deepEqual(socket.messages,[listen('resume:gain:33:sync:eq:pcm'),'clock:1']);
 assert.equal(outputs,outputCount);
 const firstTime=clock;
 const pcm=async i=>{
   const data=new ArrayBuffer(20+480*4),header=new DataView(data);
   header.setUint32(0,1000+10*i,true);header.setUint32(8,i,true);
   await socket.onmessage({data});
 };
 startTimes=[];
 await socket.onmessage({data:'clock:99:1000'});
 await socket.onmessage({data:'clock:1:4294967296'});
 await pcm(0);
 assert(!startTimes.length);
 clock+=.004;
 await socket.onmessage({data:'clock:1:1002'});
 for(let i=1;i<36;i++){clock+=.010;await pcm(i);probe()}
 assert(socket.messages.includes('clock:2'));
 assert(Math.abs(startTimes[0].t-(firstTime+.265))<.0001);
 const showQuality=get('#showQuality'),quality=get('#quality');
 assert(quality.hidden && !showQuality.checked);
 showQuality.checked=true;showQuality.onchange();
 await heartbeat();
 assert(!quality.hidden && quality.dataset.grade==='Good');
 assert.match(get('#report').textContent,/Estimated scheduling error/);
 assert.match(get('#report').textContent,/Adjustment 5 ms/);
 clock+=2;await heartbeat();
 assert.equal(quality.dataset.grade,'Weak');
 assert(!reports().length);
 const power=get('#lowPower');
 power.checked=true;power.onchange();
 await socket.onmessage({data:'viz:'+'{'.repeat(40)});
 draw(context.performance.now());
 assert([...timers.values()].includes(250));
 power.checked=false;power.onchange();
 runTimer(250);
 sync.checked=false;sync.onchange();
 assert.equal(get('#buffer').value,'125');
 assert(!get('#transport').disabled && !get('#codec').disabled);
 runTimer(100);await socket.onopen();
 assert.equal(outputs,outputCount);
 assert.deepEqual(socket.messages,[listen('resume:gain:33:eq:pcm')]);
 synchronised.close();
 console.log('Shared clock, trim, compatible output reuse, live quality and low power mode passed');

 for(const mode of ['rtc256','rtc','fixed256','rtc320']){
   const rtc=fresh();
   get('#opus').value=mode;
   rtc.ready();await tick();
   await socket.onopen();
   assert.equal(socket.message,listen('resume:gain:33:'+(mode==='fixed256'?'rtc256':mode)));
   peer.change('connected');
   const interval=async loss=>{
     clock+=2;packets+=200-loss;rx.packetsLost+=loss;await heartbeat();
   };
   const rates=()=>socket.messages.filter(m=>m.startsWith('bitrate:'));
   await interval(0);await interval(3);
   assert(!rates().length);
   await interval(4);
   if(mode!=='rtc256'){
     await interval(30);assert(!rates().length);
   }else{
     assert.deepEqual(rates(),['bitrate:128000']);
     await socket.onmessage({data:'bitrate:128000'});
     for(let n=0;n<5;n++)await interval(0);
     assert.match(get('#stats').textContent,/128 kbps target/);
     assert.equal(rates().length,1);
     await interval(0);
     assert.deepEqual(rates(),['bitrate:128000','bitrate:256000']);
     await socket.onmessage({data:'bitrate:256000'});
     await interval(0);
     assert.match(get('#report').textContent,/256 kbps target · Auto/);
     rtc.page.document.hidden=true;
     await interval(30);assert.equal(rates().length,2);
   }
   rtc.close();
 }
 console.log('Auto Opus backoff and recovery, PC acknowledgement and fixed-rate controls passed');
}
test().then(startupTests).catch(e=>{console.error(e);process.exitCode=1})
