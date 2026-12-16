const fs=require('node:fs'),vm=require('node:vm'),assert=require('node:assert/strict');
const { page, read, scripts } = require('./player-source.cjs');
const html = page();
const js = scripts(html);
let socket,peer,beat,probe,draw,startTimes=[],clock=0,chartHeight=0,packets=0;
let pairBeat,progressTick,token='0123456789abcdef'.repeat(2);
const listen=mode=>'listen:'+token+':'+mode;
const nodes={},timers=new Map(),listeners={};
function assertDisconnected(){
 assert.equal(get('#toggle').textContent,'Reconnect and Resume');
 assert(!get('#toggle').hidden && !get('#toggle').disabled);
 assert(get('main').classList.disconnected);
 assert(get('#nameHome').hidden && get('#remote').hidden && !get('#options').open);
}
function assertClosed(){
 assert(get('main').classList.disconnected && get('main').classList.closed);
 assert(get('#toggle').hidden && get('#toggle').disabled && !get('#toggle').textContent);
 assert(get('#nameHome').hidden && get('#remote').hidden && !get('#options').open);
 assert.match(get('#status').textContent,/Connection closed\s+Open AnySpeaker on Studio-PC and scan the QR code again\./);
 assert(!pairBeat && !timers.size);
}
function stopAndStayPaired(){
 assert.equal(get('#toggle').textContent,'Stop Stream');
 get('#toggle').click();
 assert(get('#stopPrompt').open);
 get('#stopOnly').click();
 assert(!get('#stopPrompt').open);
}
const brush={fillRect(){},beginPath(){},moveTo(){},lineTo(x,y){chartHeight=Math.max(chartHeight,y-150)},stroke(){}};
const colours=new Map();
const documentElement={dataset:{accent:'#001fff',scheme:'dark'},style:{setProperty(k,v){colours.set(k,v)}}};
function get(name){
 return nodes[name]??={dataset:{},style:{setProperty(k,v){this[k]=v}},
   replaceChildren(...children){
     this.firstElementChild=children.find(child=>child.tag);
     this.textContent=children.map(child=>child.textContent??child).join('');
   },
   setAttribute(k,v){this[k]=v},getAttribute(k){return this[k]},removeAttribute(k){delete this[k]},showModal(){this.open=true},close(){this.open=false;this.onclose?.()},append(child){child.parentElement=this},focus(){},blur(){},classList:{toggle(k,v){this[k]=v}},getContext:()=>brush,click(){this.onclick()}};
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
get('#remote').hidden=/<div id="remote"[^>]* hidden>/.test(html);
get('.spectrum').hidden=/<div class="spectrum"[^>]* hidden>/.test(html);
get('#guidance').textContent=html.match(/id="guidance"[^>]*>([^<]+)/)[1];
get('#rtcNote').textContent=html.match(/id="rtcNote"[^>]*>([^<]+)/)[1];
get('#status').dataset.computer='Studio-PC';
for(const id of ['pairedTemplate','closedTemplate']){
 const content=html.split('<template id="'+id+'">')[1].split('</template>')[0];
 get('#'+id).content={firstElementChild:{
   textContent:content.replace(/<[^>]*>/g,'').trim().replace('{{computer_name}}',get('#status').dataset.computer)
 }};
}
let fetchMode='fail',finishLoad,playedFrames=0,bufferSeconds=.03,outputs=0;
const rx={packetsLost:0,silentConcealedSamples:0,packetsDiscarded:0,concealedSamples:0,concealmentEvents:0,jitter:0.006};
get('audio').play=async()=>{};
const motionPreference={matches:true,addEventListener(){}};
const context={
 MediaStream:class {},
 getComputedStyle:node=>({direction:node.dir,backgroundColor:documentElement.dataset.scheme==='dark'?'#242321':'#faf9f6'}),
 async fetch(url){
   assert.equal(url,'opus.wasm?v=1');
   if(fetchMode==='fail')throw Error('unavailable');
   if(fetchMode==='wait')await new Promise(done=>{finishLoad=done});
   return {ok:true,arrayBuffer:async()=>Uint8Array.from(read('assets/opus.wasm')).buffer}
 },
 ResizeObserver:class {constructor(callback){this.callback=callback} observe(element){element.resize=this.callback}},
 document:{documentElement,body:get('body'),querySelector:get,hidden:false,addEventListener(name,fn){listeners[name]=fn},
   createElement:tag=>({tag,dataset:{},textContent:'',setAttribute(k,v){this[k]=v},
     append(...children){
       this.firstElementChild=children[0];this.lastElementChild=children.at(-1);
       this.textContent=children.map(child=>child.textContent).join('');
     },
     style:{setProperty(k,v){this[k]=v}},classList:{toggle(k,v){this[k]=v}}})},
 location:{host:'localhost:8090',pathname:'/mock/'},
 window:{matchMedia:()=>motionPreference,AudioContext:class {
   constructor(){outputs++}
   state='running';get currentTime(){return clock} resume(){} close(){}
   createBuffer(c,n,hz){return {getChannelData:()=>new Float32Array(n),duration:n/hz}}
   createBufferSource(){return {connect(){},stop(){},start(t,offset,duration){
     const span=duration??this.buffer.duration;
     startTimes.push({t,end:t+span});
     playedFrames+=Math.round(48000*span);
   }}}
 }},navigator:{audioSession:{type:'auto'}},performance:{now:()=>clock*1000+2000,timeOrigin:1000},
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
 // WebRTC getStats() runs independently of the synchronous pong handler.
 await new Promise(setImmediate);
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
function checkTheme(fill){
 const css=read('src/player/style.css').toString();
 assert.match(css,/color-scheme:only dark/);
 assert.match(css,/color-scheme:only light/);
 assert.doesNotMatch(css,/AccentColor|--orange|#f58243|245,130,67/i);
 assert.match(css,/#spectrum\{[^}]*background:var\(--wave\)/);
 assert.match(css,/@media\(prefers-reduced-motion:no-preference\)/);
 assert.match(css,/animation:panText [^;}]*linear [^;}]*infinite[;}]/);
 assert.doesNotMatch(css,/animation:panText [^;}]*alternate/);
 const rgb=value=>value.startsWith('#')?value.slice(1).match(/../g).map(c=>parseInt(c,16)):value.match(/\d+/g).map(Number);
 assert.equal(colours.get('--fill'),fill);
 assert(contrast(rgb(fill),rgb(colours.get('--on-fill')))>=4.5);
 assert.equal(colours.get('--tap'),'rgba('+rgb(fill).join(',')+',.18)');
 const [dark,light]=css.split('[data-scheme="light"]{');
 for(const [mode,colors] of Object.entries({dark,light})){
   assert(colors.includes('var(--'+mode+'-accent') && colors.includes('var(--'+mode+'-wave'));
   const canvas=rgb(colors.match(/--canvas:(#\w{6})/)[1]);
   const accent=rgb(colours.get('--'+mode+'-accent'));
   assert(contrast(accent,canvas)>=4.5);
   assert(contrast(accent,rgb(colors.match(/--surface:(#\w{6})/)[1]))>=4.5);
   const wave=colours.get('--'+mode+'-wave').match(/rgb\([\d,]+\)/g);
   assert.equal(wave.length,3);
   for(const stop of wave)assert(contrast(rgb(stop),canvas)>=3);
 }
}
async function test(){
 const pairing=socket;
 assert.equal(get('#status').textContent,'Pairing…');
 pairing.onopen();
 assert.deepEqual(pairing.messages,['pair']);
 checkTheme('#001fff');
 pairing.onmessage({data:'appearance:light:#001122'});
 assert.equal(documentElement.dataset.scheme,'dark');
 assert.equal(colours.get('--fill'),'#001fff');
 pairing.onmessage({data:'paired:invalid'});
 assert.equal(get('#status').textContent,'Pairing…');
 assert(!peer);
 // Pairing alone must never take over PC audio, even if the browser permits it.
 assert.match(html,/<button id="toggle"[^>]*>Start Stream<\/button>/);
 const element=get('audio'), playElement=element.play;
 let attempted=0;
 element.play=async()=>{attempted++};
 pairing.onmessage({data:'paired:'+token});
 assert.deepEqual(pairing.messages,['pair','now','reconnect','appearance','name:']);
 for(const hex of ['#000000','#ffffff','#3584e4','#9141ac','#f58243']){
   pairing.onmessage({data:'appearance:dark:'+hex});
   checkTheme(hex);
 }
 const palette=new Map(colours);
 for(const invalid of ['light:#bad','light:red','light:#00eezz','light:#111111;display:none','auto:#ffffff','']){
   pairing.onmessage({data:'appearance:'+invalid});
   assert.equal(documentElement.dataset.scheme,'dark');
   assert.deepEqual(colours,palette);
 }
 pairing.onmessage({data:'named:Device 1'});
 await new Promise(resolve=>setImmediate(resolve));
 assert.equal(attempted,0);
 assert.equal(outputs,0);
 assert.equal(get('#status').textContent,'Paired successfully Studio-PC');
 assert(!get('#nameHome').hidden && get('#remote').hidden);
 assert(!html.includes('id="outputHint"') && get('#presetHint').hidden);
 assert.equal(get('#toggle').textContent,'Start Stream');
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
 const qualityToggle=get('#showQuality'),statsOption=get('#statsOption');
 assert(!qualityToggle.checked && get('#quality').hidden && stats.hidden && statsOption.hidden);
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
 assert(get('#nameHome').hidden && get('.spectrum').hidden);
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
 assert.doesNotMatch(html,/id="volume(?:Down|Up|Label|Level)?"|master volume/i);
 assert.doesNotMatch(html,/id="mini(?:Track|Title|Artist|Cover)"|Go to now playing/);
 assert.match(html,/id="seek"[^>]*type="range"/);
 const media=(properties)=>socket.onmessage({data:'media:'+JSON.stringify(properties)});
 const playing={available:true,playing:true,paused:false,toggle:true,next:true,previous:true,error:null};
 // Track metadata can arrive before the PC reports a controllable player.
 assert(controls.hidden && playPause.disabled && previous.disabled && next.disabled);
 assert.equal(socket.message,'media:status');
 assert.equal(get('#toggle').textContent,'Stop Stream');
 const firstStream=socket;
 await media(playing);
 assert(!controls.hidden && !playPause.disabled);
 assert(!panel.hidden && !timeline.hidden && !seek.hidden && !seek.disabled && progress.hidden);
 assert.equal(title.textContent,'Moonrise');
 assert.equal(artist.textContent,'The Sunset Duo');
 assert.equal(album.textContent,'Summer');
 const details=get('#trackDetails'),more=get('#trackToggle'),moreLabel=get('#trackToggleLabel');
 let transitions=0;
 details.animate=(_,options)=>{transitions++;assert(options.duration<180)};
 assert(more.hidden);
 // An incoming cover or narrower screen can clip the same track after it arrives.
 const titleLine=title.firstElementChild;
 const measureLine=(line,available,full)=>{
   line.firstElementChild.clientWidth=available;
   line.firstElementChild.scrollWidth=full;
 };
 measureLine(titleLine,120,210);details.resize();
 assert.equal(titleLine.lastElementChild['aria-hidden'],'true');
 assert.equal(titleLine.lastElementChild.dataset.repeat,track.title);
 assert.equal(titleLine.textContent,track.title);
 assert.equal(titleLine.style['--travel'],'-246px');
 assert.equal(titleLine.style['--duration'],246/32+'s');
 measureLine(titleLine,180,210);details.resize();
 assert.equal(titleLine.style['--travel'],'-246px'); // Resizing does not change the loop length.
 assert(titleLine.classList.scrolling);
 assert(!more.hidden);
 more.click();
 assert(!titleLine.classList.scrolling);
 assert.equal(more['aria-expanded'],'true');
 assert.equal(moreLabel.textContent,'Show less');
 assert.equal(transitions,1);
 motionPreference.matches=false;
 measureLine(titleLine,210,210);details.resize();
 assert(!more.hidden);
 more.click();
 assert(more.hidden && more['aria-expanded']==='false');
 assert(!titleLine.classList.scrolling);
 assert.equal(transitions,1); // Reduced motion still applies the change synchronously.
 motionPreference.matches=true;
 assert.equal(get('#trackSource').textContent,'VLC');
 assert.equal(get('#trackState').textContent,'Playing');
 assert.equal(elapsed.textContent,'0:02');
 assert.equal(duration.textContent,'1:02:03');
 assert.equal(seek['aria-valuetext'],'0:02 of 1:02:03');
 const timeBefore=clock;
 clock+=2;progressTick();
 assert.equal(elapsed.textContent,'0:05'); // Extrapolate the media player's rate.
 nowPlaying({...track,playing:false,paused:true,positionMs:5000});
 assert.equal(title.firstElementChild,titleLine);
 assert.equal(card.playbackState,'paused');
 assert.equal(transitions,1); // Position and status updates must not replay the transition.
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
 assert.equal(seek.style['--level'],96000*100/track.durationMs+'%');
 assert.equal(seekCount(),0);
 seek.onchange();
 assert.equal(firstStream.message,'media:seek:'+track.id+':96000');
 seek.onchange();
 assert.equal(seekCount(),1);
 seek.value='24000';seek.oninput();seek.onpointercancel();seek.onchange();
 assert.equal(seek.value,'96000');
 assert.equal(seek.style['--level'],96000*100/track.durationMs+'%');
 assert.equal(seekCount(),1);
 // The player may close while a listener is dragging the seek bar.
 seek.value='42000';seek.oninput();
 await media({available:false});
 assert(controls.hidden && !panel.hidden && seek.value==='96000');
 await media(playing);
 seek.onchange();
 assert(!controls.hidden && seekCount()===1);
 // A stopped player can keep its transport flags, even after the last track.
 // A later metadata update must not restore controls on its own.
 await media({...playing,playing:false});
 nowPlaying(track);
 assert(controls.hidden && playPause.disabled && previous.disabled && next.disabled);
 const sent=firstStream.messages.length;
 playPause.click();next.click();seek.oninput();seek.onchange();
 assert.equal(firstStream.messages.length,sent);
 // Seek can be the only usable control. Read-only progress doesn't qualify.
 const keys=get('.transportKeys');
 const noKeys={...playing,toggle:false,next:false,previous:false};
 await media(noKeys);
 assert(!controls.hidden && keys.hidden && !seek.disabled);
 nowPlaying({...track,canSeek:false});
 assert(controls.hidden && !panel.hidden && !progress.hidden);
 nowPlaying({...track,positionMs:null});
 assert(controls.hidden);
 nowPlaying(track);
 assert(!controls.hidden && keys.hidden);
 nowPlaying(null);
 assert(controls.hidden);
 await media(playing);
 assert(!controls.hidden && !keys.hidden);
 const longSource='A very long player name '.repeat(10).trim();
 const source=get('#trackSource');
 nowPlaying({...track,source:longSource,title:'Long title '.repeat(20)});
 source.dir='rtl';
 measureLine(source.firstElementChild,96,640);details.resize();
 assert.equal(source.firstElementChild.style['--travel'],'676px');
 assert(!more.hidden && source.textContent===longSource);
 more.click();
 nowPlaying({...track,source:longSource,paused:true,playing:false});
 assert.equal(more['aria-expanded'],'true');
 source.dir='ltr';
 seek.onpointerdown();seek.value='55000';seek.oninput();
 const replacement={...track,id:'b'.repeat(32),title:'<img src="art">',album:null,artist:null};
 const beforeTrack=transitions;
 nowPlaying(replacement);assert.equal(transitions,beforeTrack+1);
 image();seek.value='55001';seek.oninput();seek.onpointerup();seek.onchange();
 assert.equal(seekCount(),1); // Never seek a replacement track.
 assert(more.hidden && more['aria-expanded']==='false');
 assert.equal(moreLabel.textContent,'Show more');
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
 assert(!controls.hidden);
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
 pairing.onmessage({data:'appearance:dark:#ffcd22'});
 checkTheme('#ffcd22');
 pairing.onmessage({data:'appearance:light:#ffcd22'});
 assert.equal(documentElement.dataset.scheme,'light');
 assert.equal(get('meta[name="color-scheme"]').content,'light');
 assert.equal(get('meta[name="theme-color"]').content,'#faf9f6');
 assert.equal(brush.fillStyle,'#faf9f6');
 checkTheme('#ffcd22');
 assert.equal(socket,firstStream);
 assert.equal(get('#status').textContent,'Playing from Studio-PC');
 await media(playing);
 assert.equal(playPause['aria-label'],'Pause');
 const oldNext=handlers.get('nexttrack');
 oldNext();assert.equal(socket.message,'media:next');
 handlers.get('pause')();assert.equal(socket.message,'media:pause');
 playPause.click();assert.equal(socket.message,'media:pause');
 await media({...playing,paused:true,playing:false,previous:false});
 assert(!controls.hidden);
 assert.equal(get('#status').textContent,'Media paused on Studio-PC');
 assert.equal(playPause['aria-label'],'Play');
 previous.click();assert.equal(socket.message,'media:pause'); // Unavailable actions stay disabled.
 playPause.click();assert.equal(socket.message,'media:play');
 await media(playing);
 previous.click();assert.equal(socket.message,'media:previous');
 next.click();assert.equal(socket.message,'media:next');
 await media({...playing,error:'This control is unavailable.'});
 assert(!controls.hidden);
 assert.match(get('#mediaStatus').textContent,/unavailable/);
 await media({...noKeys,paused:true,playing:false});
 assert(controls.hidden && get('#status').textContent==='Media paused on Studio-PC');
 for(const key of ['toggle','previous','next']){
   await media({...noKeys,[key]:true});
   assert(!controls.hidden && !keys.hidden && panel.hidden);
   await media(noKeys);
   assert(controls.hidden && playPause.disabled && previous.disabled && next.disabled);
 }
 await media({available:true,playing:true});
 assert(controls.hidden && get('#toggle').textContent==='Stop Stream');
 await media({available:false});
 assert(controls.hidden && playPause.disabled && previous.disabled && next.disabled);
 await socket.onmessage({data:'media:not JSON'});
 assert(controls.hidden);
 // Discovery continues while hidden, even with track sharing off.
 context.refreshMedia();
 assert.equal(socket.message,'media:status');
 await media(playing);
 assert(!controls.hidden && !playPause.disabled && panel.hidden);
 assert.equal(get('#mediaStatus').textContent,'');
 assert.equal(socket,firstStream);
 assert(!peer.closed && socket.readyState===1);
 // Media controls work without subscribing to a mixer or changing levels.
 assert(!pairing.messages.some(m=>/^(mixer$|(?:volume|level|master):)/.test(m)));
 assert(!socket.messages.some(m=>/^(volume|level|master|name):/.test(m)));
 assert.equal(get('#status').textContent,'Playing from Studio-PC');
 assert.equal(get('#toggle').textContent,'Stop Stream');
 assert(get('#presetHint').hidden && !get('#presets').disabled && !get('#transport').disabled);
 clock+=2;await heartbeat();
 assert(stats.hidden && stats.textContent.includes('WebRTC'));
 const live=socket;
 qualityToggle.checked=true;qualityToggle.onchange();
 assert(!get('#quality').hidden && !statsOption.hidden && showStats.checked && !stats.hidden);
 showStats.checked=false;showStats.onchange();
 assert(stats.hidden && !get('#quality').hidden);
 showStats.checked=true;showStats.onchange();
 assert(!stats.hidden);
 qualityToggle.checked=false;qualityToggle.onchange();
 assert(stats.hidden && get('#quality').hidden && statsOption.hidden);
 assert(!get('#share').checked && socket===live && !socket.messages.includes('diag:on'));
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
 get('#toggle').click();
 assert(get('#stopPrompt').open && socket===firstStream && socket.readyState===1);
 get('#cancelStop').click();
 assert(!get('#stopPrompt').open && !panel.hidden && cover.src);
 assert.equal(get('#toggle').textContent,'Stop Stream');
 assert.equal(pairing.readyState,1);
 stopAndStayPaired();
 nowPlaying(track);image();
 assert.equal(card.metadata,null);
 assert.equal(card.playbackState,'none');
 assert(!handlers.size);
 assert(panel.hidden && !cover.src && !title.textContent && !progressTick);
 assert(!home.hidden);
 assert.equal(session.type,'auto');
 assert.equal(get('#status').textContent,'Paired successfully Studio-PC');
 assert.equal(pairing.readyState,1);
 pairBeat();assert.equal(pairing.message,'ping:2');
 pairing.onmessage({data:'pong:2'});
 assert(controls.hidden && playPause.disabled && firstStream.readyState===3);
 const countAfterStop=firstStream.messages.length;
 const pairCountAfterStop=pairing.messages.length;
 playPause.click();previous.click();
 assert.equal(firstStream.messages.length,countAfterStop);
 assert.equal(pairing.messages.length,pairCountAfterStop);
 assert(get('#presetHint').hidden && !stats.textContent);
 get('#transport').value='adaptive';get('#transport').onchange();
 const guidance=get('#guidance');
 assert.match(guidance.textContent,/foreground/);
 get('#toggle').click();await socket.onopen();
 assert.equal(session.type,'playback');
 delete context.navigator.audioSession;
 assert.equal(socket.message,listen('video:ima'));
 assert.equal(get('#musicNote').hidden,false);
 const block=new ArrayBuffer(24+512),header=new DataView(block);
 for(let i=0;i<150;i++){
   clock=i*505/48000;
   header.setUint32(0,Math.round(clock*1000),true);
   header.setUint32(8,i,true);
   header.setInt16(24,i<40?500:0,true);
   await socket.onmessage({data:block});
   if(i===30||i===65)assert.equal(get('#status').textContent,'Playing from Studio-PC');
 }
 assert.equal(get('#status').textContent,'Connected · Studio-PC is sending silence');
 assert(controls.hidden);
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
 assert(controls.hidden);
 await media(playing);
 assert(!controls.hidden);
 playPause.click();
 oldNext(); // A stale hardware action cannot affect the new stream.
 assert.equal(socket.message,'media:pause');
 assert.equal(get('#toggle').textContent,'Stop Stream');
 // A missing status reply hides stale actions without ending the stream.
 clock+=6;context.refreshMedia();
 assert(controls.hidden && playPause.disabled && !panel.hidden);
 assert.equal(socket.message,'media:status');
 await media(playing);
 assert(!controls.hidden && !playPause.disabled);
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
   assert(get('#presetHint').hidden && !get('#presetHint').textContent);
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
 assert(!get('#presetHint').hidden);
 assert(!get('#smooth').checked);
 choose('auto');
 assert(get('#presetHint').hidden && !get('#presetHint').textContent);
 assert.equal(get('#transport').value,'rtc');
 choose('video');
 get('#eq').checked=true;
 get('#toggle').click();await socket.onopen();
 assert.equal(socket.message,listen('eq:video:music'));
 socket.onclose({code:1006});runTimer(400);await socket.onopen();
 assert.equal(socket.message,listen('resume:eq:video:music'));
 get('#eq').checked=false;get('#eq').onchange();
 assert.equal(pairing.message,'switch');
 assert.equal(socket.readyState,1);
 pairing.onmessage({data:'switch:ready'});
 assert.equal(socket.readyState,3);
 runTimer(100);await socket.onopen();
 assert.equal(socket.message,listen('resume:video:music'));
 consent(true);
 const switchCount=pairing.messages.filter(m=>m==='switch').length;
 choose('music');choose('smooth');
 context.navigator.audioSession={type:'auto'};
 choose('auto');
 assert.equal(context.navigator.audioSession.type,'playback');
 delete context.navigator.audioSession;
 assert.equal(get('#toggle').textContent,'Cancel');
 assert.equal(timers.size,1);
 assert.equal(pairing.messages.filter(m=>m==='switch').length,switchCount+1);
 pairing.onmessage({data:'switch:ready'});
 runTimer(100);await socket.onopen();
 assert.deepEqual(socket.messages,[listen('resume:rtc256'),'diag:on']);
 peer.change('connected');
 assert.equal(get('#status').textContent,'Playing from Studio-PC');
 assert(get('#presetHint').hidden && stats.hidden);
 consent(false);
 get('#opus').value='rtc320';get('#opus').onchange();
 assert(!peer.closed);
 pairing.onmessage({data:'switch:ready'});
 assert(peer.closed);
 runTimer(100);await socket.onopen();
 assert.equal(socket.message,listen('resume:rtc320'));
 get('#transport').value='adaptive';get('#transport').onchange();
 get('#codec').value='pcm';get('#codec').onchange();
 get('#buffer').value='125';get('#buffer').onchange();
 pairing.onmessage({data:'switch:ready'});
 runTimer(100);await socket.onopen();
 assert.equal(socket.message,listen('resume:pcm'));
 socket.onclose({code:4001});
 assert.equal(timers.size,0);
 choose('video');
 assert.equal(get('#toggle').textContent,'Start Stream');
 get('#toggle').click();await socket.onopen();
 choose('music');get('#toggle').click();
 assert.equal(pairing.message,'switch:cancel');
 // A delayed confirmation from the cancelled change must not retire a
 // new playback socket before the desktop has acknowledged this switch.
 get('#toggle').click();await socket.onopen();
 choose('smooth');
 pairing.onmessage({data:'switch:ready'});
 assert.equal(socket.readyState,1);
 pairing.onmessage({data:'switch:ready'});
 assert.equal(socket.readyState,3);
 get('#toggle').click();
 assert.equal(timers.size,0);
 assert.equal(get('#toggle').textContent,'Start Stream');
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
 stopAndStayPaired();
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
     assert.equal(socket.onmessage({data}),undefined,'audio packets do not create promises');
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
   consent(false);stopAndStayPaired();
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
 consent(false);stopAndStayPaired();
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
   stopAndStayPaired();assert.equal(socket.readyState,3);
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
 assert.equal(get('#toggle').textContent,'Start Stream');
 assert.match(get('#status').textContent,/Stopped on PC/);
 get('#toggle').click();socket.onopen();assert.equal(socket.message,listen('pcm'));
 await socket.onmessage({data:'stopped'});
 assert.equal(socket.readyState,3);
 assert.equal(timers.size,0);
 assert.equal(get('#toggle').textContent,'Start Stream');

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
   socket.onclose({code:1006});runTimer(400);socket.onopen();
   assert.equal(socket.message,listen('resume:'+mode));
   if(mode==='rtc')get('#toggle').click(); // The retry is still connecting.
   else {
     peer.change('connected');
     stopAndStayPaired();
   }
 }
 get('#toggle').click();socket.onopen();
 await socket.onmessage({data:'stopped'});
 assert(peer.closed);assert.equal(timers.size,0);
 assert.equal(get('#toggle').textContent,'Start Stream');
 console.log('Desktop stop, retry suppression and manual restart passed');
 console.log('Remote media keys, reconnects and Stop Stream without volume controls passed');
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
 assert.equal(get('#toggle').textContent,'Start Stream');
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
  stopAndStayPaired();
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
 stopAndStayPaired();resolveQuiet(snapshot);await pendingQuiet;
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
 stopAndStayPaired();
 delete context.navigator.audioSession;
 delete context.navigator.mediaSession;
 console.log('Playback session on Start Stream, lock, unlock and reconnect, with browser fallback passed');
 await startRTC();
 peer.ontrack({track:{},receiver:{}});
 peer.change('connected');await heartbeat();
 assert.match(get('#report').textContent,/browser managed/);
 clock+=3;packets+=300;await heartbeat();
 assert.match(get('#report').textContent,/Timer delay 1000 ms/);
 stopAndStayPaired();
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
 assert.equal(get('#status').textContent,'Paired successfully Studio-PC');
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
 assert(!get('main').classList.disconnected);
 const restored=socket;
 assert.notEqual(restored,pairing);
 restored.onopen();assert.equal(restored.message,'pair');
 get('#toggle').click();
 assert.equal(get('#toggle').textContent,'Cancel');
 get('#toggle').click();
 token='f'.repeat(32);
 restored.onmessage({data:'paired:'+token});
 assert.deepEqual(restored.messages,['pair','now','reconnect','appearance','name:']);
 restored.onmessage({data:'named:Device 2'});
 stale({data:'named:Study'});
 assert.equal(name.value,'Device 2');
 restored.onmessage({data:'appearance:dark:#4444aa'});
 stale({data:'appearance:light:#ffccdd'});
 assert.equal(documentElement.dataset.scheme,'dark');
 assert.equal(get('meta[name="color-scheme"]').content,'dark');
 assert.equal(get('meta[name="theme-color"]').content,'#242321');
 assert.equal(brush.fillStyle,'#242321');
 checkTheme('#4444aa');
 assert.equal(restored,socket);
 assert.equal(get('#toggle').textContent,'Start Stream');
 assert.equal(get('#status').textContent,'Paired successfully Studio-PC');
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
 assertDisconnected();
 const beforePlay=outputs;
 get('#toggle').click();
 assert(get('main').classList.disconnected && get('#toggle').textContent==='Cancel');
 assert.equal(outputs,beforePlay+1); // Unlock Web Audio in the original gesture.
 const fresh=socket;fresh.onopen();
 assert.deepEqual(fresh.messages,['pair']);
 token='9'.repeat(32);
 fresh.onmessage({data:'paired:'+token});
 assert.deepEqual(fresh.messages,['pair','now','reconnect','appearance','name:']);
 assert(!get('main').classList.disconnected);
 assert.notEqual(socket,fresh); // Reconnect and Resume waits for the pairing reply.
 assert.equal(outputs,beforePlay+1);
 await socket.onopen();
 assert.equal(socket.message,listen('eq:video:music'));
 await socket.onmessage({data:'Error: Pairing expired.'});
 assert.equal(fresh.readyState,3);
 assert.equal(socket.readyState,3);
 assert.equal(timers.size,0);
 get('#toggle').click();socket.onopen();
 socket.onmessage({data:'Error: All device slots are in use.'});
 assert.equal(socket.readyState,3);
 assert.equal(pairBeat,null);
 assert.match(get('#status').textContent,/device slots/);
 assertDisconnected();
 // Losing the pairing while retrying a stream cancels the retry.
 get('#toggle').click();
 const retry=socket;retry.onopen();
 retry.onmessage({data:'paired:'+token});
 assert.deepEqual(retry.messages,['pair','now','reconnect','appearance','name:']);
 name.value='Bedroom';
 retry.onmessage({data:'named:Device 3'});
 assert.equal(name.value,'Bedroom'); // The reply arrived mid-edit.
 name.onchange();
 assert.equal(retry.message,'name:Bedroom');
 retry.onmessage({data:'named:Bedroom'});
 // Reconnect and Resume starts playback as soon as the pairing reply arrives.
 assert.notEqual(socket,retry);
 pairBeat();assert.equal(retry.message,'ping:1');
 retry.onmessage({data:'pong:1'});
 await socket.onopen();
 assert.equal(socket.message,listen('eq:video:music'));
 socket.onclose({code:1006});
 assert.equal(get('#toggle').textContent,'Cancel');
 retry.onclose({code:1006});
 assert.equal(pairBeat,null);
 assert.equal(timers.size,0);
 assertDisconnected();
 assert.match(get('#status').textContent,/Disconnected/);
 console.log('Idle pairing, negotiated Opus payloads, token expiry and fresh pairing passed');
 // Either socket can deliver the PC disconnect first. Only a new reconnect tap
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
   delayedClose?.({code:4002});
   await socket.onopen();
   assert.equal(socket.message,listen('eq:video:ima'));
   await socket.onmessage({data:block});
   assert(controls.hidden);
   await media(playing);
   assert(!controls.hidden);
   name.value='Kitchen';name.onchange();
   if(phase==='idle' || phase==='retry'){
     socket.onclose({code:phase==='idle'?4001:1006});
     assert.equal(page.readyState,1);
     assert.equal(get('#toggle').textContent,phase==='idle'?'Start Stream':'Cancel');
   }
   const streamFirst=phase==='stream first';
   if(phase==='idle')get('#settings').click();
   delayedClose=(streamFirst?page:socket).onclose;
   (streamFirst?socket:page).onclose({code:4002});
   assert.equal(socket.readyState,3);
   assert.equal(page.readyState,3);
   assert.equal(pairBeat,null);
   assert.equal(timers.size,0);
   assert.equal(name.value,'');
   assert(controls.hidden);
   assertDisconnected();
   assert.equal(get('#status').textContent,'Disconnected by PC');
 }
 console.log('PC disconnect while idle, streaming or retrying and manual re-pairing passed');
 console.log('Device names, immediate pairing and Stop Stream passed');
 console.log('Shared now playing, inline artwork, partial tracks, progress, seeking and privacy clearing passed');
 console.log('Live desktop scheme and accent, contrast, motion preferences and stale pairing isolation passed');
 console.log('Diagnostics opt-in, opt-out, reconnect, fresh counters and async cancellation passed');
 console.log('WebRTC jitter buffer, stalled media, disconnect grace, retries and fallback passed');
}
async function startupTests(){
 const audio=get('audio'),toggle=get('#toggle');
 const tick=()=>new Promise(resolve=>setImmediate(resolve));
 function fresh({play=async()=>{},hidden=false,adaptive=false,Audio=context.window.AudioContext,Worker,localStorage}={}){
   audio.play=play;
   get('#transport').value=adaptive?'adaptive':'rtc';
   get('#codec').value='pcm';
   get('#buffer').value='125';
   get('#opus').value='rtc256';
   get('#options').open=false;
   const page={...context,window:{AudioContext:Audio},document:{...context.document,hidden},
     RTCPeerConnection:rtcConstructor,Worker,Blob,URL,localStorage};
   vm.runInNewContext(js,page);
   const pairing=socket;
   pairing.onopen();
   const ready=()=>{
     pairing.onmessage({data:'paired:'+token});
     pairing.onmessage({data:'named:Device 4'});
   };
   const start=()=>{
     ready();
     assert.equal(socket,pairing);
     assert.equal(toggle.textContent,'Start Stream');
     toggle.click();
   };
   return {pairing,ready,start,page,close:()=>{page.window.onpagehide();assert(!timers.size)}};
 }
 // Older pages could enable stats independently of connection quality.
 const saved=new Map([['anyspeaker.showStats','true']]);
 const localStorage={getItem:key=>saved.get(key)??null,setItem:(key,value)=>saved.set(key,value)};
 const old=fresh({localStorage});
 assert(get('#stats').hidden && get('#quality').hidden && get('#statsOption').hidden);
 get('#showQuality').checked=true;get('#showQuality').onchange();
 assert(!get('#stats').hidden && !get('#quality').hidden);
 get('#showStats').checked=false;get('#showStats').onchange();
 old.close();
 const restored=fresh({localStorage});
 assert(!get('#quality').hidden && get('#stats').hidden && !get('#statsOption').hidden);
 restored.close();
 // A quiet stream should leave the canvas idle once the bars have settled.
 const idle=fresh({adaptive:true});
 idle.start();await socket.onopen();
 function render(){
   const frame=draw;
   draw=null;chartHeight=0;
   frame(idle.page.performance.now());
 }
 function waveform(char){
   clock+=.05;
   socket.onmessage({data:'viz:'+char.repeat(40)});
 }
 render();
 for(let i=0;i<200;i++)waveform('!');
 assert.equal(draw,null);
 idle.page.colourCanvas();render();
 assert.equal(draw,null);
 idle.page.document.hidden=true;
 idle.page.colourCanvas();render();
 idle.page.document.hidden=false;
 waveform('!');render();
 assert.equal(draw,null);
 waveform('{');render();
 assert(chartHeight>60);
 for(let i=0;i<40;i++){
   waveform('!');
   if(draw)render();
 }
 assert(chartHeight<1);
 assert.equal(draw,null);
 waveform('{');render();
 assert(chartHeight>60);
 idle.close();
 const initial=fresh();
 initial.start();
 await socket.onopen();
 assert.equal(socket.message,listen('rtc256'));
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
 initial.ready();
 assert.equal(toggle.textContent,'Start Stream');
 assert.equal(socket,first); // No second automatic attempt after PC Stop.
 initial.close();
 assert(!audio.loop && !audio.src);

 // Safari can suspend every new AudioContext made outside the initial tap.
 // A stalled handshake and a socket close racing the retry must keep the
 // first unlocked output and the paired page.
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
 assert.equal(negotiating.message,listen('rtc256'));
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
   assert.equal(socket.message,listen('resume:pcm'));
   if(error)await socket.onmessage({data:'Error: '+error});
 }
 assert.equal(opened,1);
 assert.equal(closed,0);
 assert.equal(slow.pairing.readyState,1);
 await socket.onmessage({data:new ArrayBuffer(20+4096)});
 assert.equal(toggle.textContent,'Stop Stream');
 assert(!fallback.hidden && fallback.textContent.includes('WebRTC timed out'));
 stopAndStayPaired();
 assert(fallback.hidden && rtcNote.hidden);
 assert.equal(closed,1);
 slow.close();
 console.log('One tap survives slow ICE, an early disconnect and a late PC socket close');

 // Keep the reason visible without opening Settings or enabling stats.
 // A network timeout alone cannot tell us whether a firewall is involved.
 for(const failure of ['timeout','failed','pc']){
   const test=fresh();
   test.start();await socket.onopen();
   await socket.onmessage({data:'v=0\r\n'});
   if(failure==='timeout')runTimer(1800);
   if(failure==='failed')peer.change('failed');
   if(failure==='pc')await socket.onmessage({data:'Error: WebRTC timed out. Select Adaptive.'});
   assert.deepEqual(socket.messages.filter(m=>m.startsWith('rtc:')),
     failure==='failed'?[]:['rtc:timeout']);
   assert(!test.pairing.messages.includes('rtc:timeout'));
   runTimer(100);await socket.onopen();
   assert.equal(socket.message,listen('resume:pcm'));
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
   test.start();await socket.onopen();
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
 background.page.document.hidden=false;
 listeners.visibilitychange();
 await tick();
 assert.equal(socket,background.pairing);
 assert.equal(toggle.textContent,'Start Stream');
 toggle.click();
 await socket.onopen();
 assert.equal(socket.message,listen('rtc256'));
 const started=socket;
 socket.onclose({code:4001});
 background.page.document.hidden=true;
 listeners.visibilitychange();
 background.page.document.hidden=false;
 listeners.visibilitychange();
 await tick();
 assert.equal(socket,started);
 assert.match(get('#status').textContent,/Stopped on PC/);
 background.close();

 // Neither a tap elsewhere on the page nor changing a setting implies consent to start.
 for(const adaptive of [false,true]){
   let prepared=0;
   const before=outputs;
   const waiting=fresh({adaptive,play:async()=>{prepared++}});
   const tap={isTrusted:true,target:{closest:()=>null}};
   get('main').onclick?.(tap);
   waiting.ready();
   get('main').onclick?.(tap);
   get('#auto').onclick?.(tap);
   get('#music').checked=true;
   get('#music').onchange(tap);
   get('#eq').checked=true;
   get('#eq').onchange(tap);
   await tick();
   assert.equal(outputs,before);
   assert.equal(prepared,0);
   assert.equal(socket,waiting.pairing);
   assert.equal(toggle.textContent,'Start Stream');
   waiting.page.window.AudioContext=class extends context.window.AudioContext {
     createOscillator(){return {connect:node=>node,start(){},stop(){this.onended()}}}
     createGain(){return {gain:{},connect(){}}}
   };
   get('#test').click();
   assert.equal(outputs,before+1);
   assert.equal(socket,waiting.pairing);
   assert.equal(toggle.textContent,'Start Stream');
   waiting.close();
 }

 const cancelled=fresh();
 toggle.click();toggle.click();
 cancelled.ready();
 await tick();
 assert.equal(socket,cancelled.pairing);
 assert.equal(toggle.textContent,'Start Stream');
 cancelled.close();

 let allow;
 const pending=fresh({play:()=>new Promise(resolve=>{allow=resolve})});
 pending.start();
 audio.play=async()=>{};
 await socket.onopen();
 const manual=socket;
 assert.equal(manual.message,listen('rtc256'));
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
 assert.equal(toggle.textContent,'Start Stream');
 assert(!audio.controls);
 pending.close();

 // Some phones accept the silent WAV during a tap but require another
 // gesture with the *incoming stream* already attached to the element.
 const blocked=async()=>{throw new DOMException('Tap required','NotAllowedError')};
 for(const action of ['play','no-context','timeout','stop','replace','pending']){
   const page=fresh(action==='no-context'?{Audio:null}:{});
   page.start();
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
   assert.equal(toggle.textContent,'Start Stream');
   assert.equal(get('#status').textContent,'Tap Start Stream to try again.');
   assert(get('.spectrum').hidden);
   if(action==='play'||action==='no-context'){
     audio.play=async()=>{audio.paused=false};
     toggle.click();
     assert.equal(audio.paused,false);
     assert.equal(audio.srcObject,stream);
     assert.equal(peer,active);
     assert.equal(socket,streamSocket);
     await tick();
     assert.equal(toggle.textContent,'Stop Stream');
     assert.equal(get('#status').textContent,'Playing from Studio-PC');
     assert.equal(get('.spectrum').hidden,false);
     await socket.onmessage({data:'media:{"available":true,"paused":true}'});
     assert(get('.spectrum').hidden);
     await socket.onmessage({data:'media:{"available":true,"playing":true}'});
     assert.equal(get('.spectrum').hidden,false);
     stopAndStayPaired();
     assert(get('.spectrum').hidden);
   }else if(action==='replace'){
     audio.play=async()=>{audio.paused=false};
     peer.ontrack({track:{},receiver:{}});
     track.onended();
     await tick();
     assert.equal(toggle.textContent,'Stop Stream');
     assert(!active.closed);
     stopAndStayPaired();
   }else if(action==='pending'){
     audio.play=()=>new Promise(()=>{});
     toggle.click();
     assert.equal(toggle.textContent,'Cancel');
     runTimer(8000);
   }else if(action==='timeout')runTimer(8000);
   else await socket.onmessage({data:'stopped'});
   assert(active.closed && streamSocket.readyState===3);
   assert.equal(page.pairing.readyState,1);
   assert.equal(toggle.textContent,'Start Stream');
   assert(!timers.size);
   page.close();
 }
 console.log('WebRTC permission retry on the attached track, timeout and PC Stop passed');

 const adapted=fresh({adaptive:true});
 adapted.start();
 await socket.onopen();
 assert.equal(socket.message,listen('pcm'));
 adapted.close();
 console.log('Manual Start Stream, idle controls, cancellation and stale media callbacks passed');

 for(const action of ['disconnect','pc','escape']){
   const p=fresh({adaptive:true});
   p.start();await socket.onopen();
   await socket.onmessage({data:new ArrayBuffer(20+4096)});
   const stream=socket,prompt=get('#stopPrompt');
   assert.equal(toggle.getAttribute('aria-haspopup'),'dialog');
   toggle.click();
   assert(prompt.open && stream.readyState===1 && p.pairing.readyState===1);
   assert.equal(get('#deviceName').value,'Device 4');
   if(action==='disconnect'){
     get('#stopDisconnect').click();
     assert.equal(p.pairing.readyState,3);
     assert.equal(stream.readyState,3);
     assert.equal(get('#deviceName').value,'');
     assert.equal(get('#status').textContent,'Disconnected');
     assertDisconnected();
     toggle.click();
     const cancelled=socket;
     cancelled.onopen();
     const staleReply=cancelled.onmessage;
     toggle.click();
     staleReply({data:'paired:'+token});
     assert.equal(cancelled.readyState,3);
     assertDisconnected();
     toggle.click();
     socket.onclose({code:1006});
     assertClosed();
   }else if(action==='pc'){
     await stream.onmessage({data:'stopped'});
     assert(!prompt.open && stream.readyState===3);
     get('#stopDisconnect').click(); // A late confirmation must not remove this pairing.
     assert.equal(p.pairing.readyState,1);
     assert.match(get('#status').textContent,/Stopped on PC/);
   }else{
     prompt.oncancel();prompt.close();
     assert(stream.readyState===1 && p.pairing.readyState===1);
     stopAndStayPaired();
     assert(stream.readyState===3 && p.pairing.readyState===1);
     assert(!get('main').classList.disconnected && toggle.textContent==='Start Stream');
     assert.equal(get('#deviceName').value,'Device 4');
   }
   assert(!prompt.open);
   assert(!toggle.getAttribute('aria-haspopup'));
   p.close();
 }
 console.log('Stop confirmation, cancellation, desktop stop and explicit device disconnect passed');

 // A retiring server or a failed manual reconnect needs a new scan. Even
 // a stale click or a back/forward cache restore must not retry this page.
 for(const action of ['quit','policy','timeout','expired']){
   const p=fresh({adaptive:true});
   p.start();await socket.onopen();
   const stream=socket;
   if(action==='quit'||action==='policy'){
     p.pairing.onclose({code:action==='quit'?1001:1008});
   }else{
     p.pairing.onclose({code:4002});
     assertDisconnected();
     toggle.click();
     assert.equal(get('#status').textContent,'Reconnecting…');
     socket.onopen();
     if(action==='timeout'){clock+=10;pairBeat()}
     else socket.onmessage({data:'Error: Pairing expired.'});
   }
   assertClosed();
   assert.equal(stream.readyState,3);
   const last=socket;
   toggle.click();
   p.page.window.ononline();
   p.page.window.onpagehide();
   p.page.window.onpageshow({persisted:true});
   assert.equal(socket,last);
   assertClosed();
   p.close();
 }
 console.log('Closed links request a new QR scan without a reconnect loop');

 // Only the in-memory ticket can restore an interrupted pairing. A Stop,
 // manual cancellation, expired ticket or hidden page must end the retry.
 const ticket='a'.repeat(32),rotated='c'.repeat(32),rejoined='b'.repeat(32);
 for(const action of ['join','cancel','expired','timeout','hidden','stop','idle','heartbeat','clean-expiry','audio-first']){
   const p=fresh({adaptive:true});
   p.start();
   p.pairing.onmessage({data:'reconnect:'+ticket});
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
     assertDisconnected();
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
     assert.deepEqual(pairing.messages,['rejoin:'+ticket,'now','reconnect','appearance']);
     stale({data:'named:Wrong device'});
     assert.equal(get('#deviceName').value,'Device 4');
     assert.notEqual(pairing,socket);
     pairing.onmessage({data:'reconnect:'+rotated});
     await socket.onopen();
     assert.equal(socket.message,'listen:'+rejoined+':resume:pcm');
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
   assertDisconnected();
   assert.equal(socket.readyState,3);
   assert(!socket.messages.includes('pair'));
   p.close();
 }
 console.log('Bounded Wi-Fi rejoin, ticket rotation, stale sockets, Cancel and PC Stop passed');

 const synchronised=fresh({adaptive:true}),sync=get('#syncDevices'),trim=get('#trim');
 synchronised.start();
 await socket.onopen();
 const outputCount=outputs;
 trim.value='5';
 get('#eq').checked=true;
 sync.checked=true;sync.onchange();
 assert(get('#transport').disabled && get('#codec').disabled && get('#buffer').disabled);
 assert.equal(get('#buffer').value,'250');
 synchronised.pairing.onmessage({data:'switch:ready'});
 runTimer(100);await socket.onopen();
 assert.deepEqual(socket.messages,[listen('resume:sync:eq:pcm'),'clock:1']);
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
 assert(!quality.hidden && !get('#stats').hidden && quality.dataset.grade==='Good');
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
 synchronised.pairing.onmessage({data:'switch:ready'});
 runTimer(100);await socket.onopen();
 assert.equal(outputs,outputCount);
 assert.deepEqual(socket.messages,[listen('resume:eq:pcm')]);
 synchronised.close();
 console.log('Shared clock, trim, compatible output reuse, live quality and low power mode passed');

 for(const mode of ['rtc256','rtc','fixed256','rtc320']){
   const rtc=fresh();
   get('#opus').value=mode;
   rtc.start();
   await socket.onopen();
   assert.equal(socket.message,listen(mode==='fixed256'?'rtc256':mode));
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

 // The page must keep ownership of pairing, user gestures and desktop Stop
 // decisions even when the audio socket runs in a separate thread.
 let backgroundSocket;
 class FakeWorker {
   constructor(url){
     assert.match(url,/^blob:/);
     backgroundSocket=this;
   }
   messages=[];
   postMessage(data){assert(!this.terminated);this.messages.push(data)}
   emit(data){this.onmessage({data})}
   terminate(){this.terminated=true}
 }
 // Closing an Adaptive worker also closes its WebSocket. Keep it alive
 // until the pairing socket confirms the desktop will hold the route.
 for(const action of ['ready','timeout','cancel']){
   const test=fresh({adaptive:true,Worker:FakeWorker});
   test.start();
   const worker=backgroundSocket;
   worker.emit({open:true});
   get('#music').checked=true;
   get('#music').onchange();
   assert.equal(test.pairing.message,'switch');
   assert(!worker.terminated);
   if(action==='ready'){
     test.pairing.onmessage({data:'switch:ready'});
     assert(worker.terminated);
     runTimer(100);
     assert.notEqual(backgroundSocket,worker);
     backgroundSocket.emit({open:true});
     assert.equal(backgroundSocket.messages[1],listen('resume:flac'));
   }else{
     if(action==='timeout')runTimer(2000);
     else toggle.click();
     assert(worker.terminated);
     assert.equal(test.pairing.message,'switch:cancel');
     test.pairing.onmessage({data:'switch:ready'});
     assert.equal(timers.size,0);
     assert.equal(toggle.textContent,'Start Stream');
   }
   test.close();
 }
 for(const action of ['stop','disconnect','crash','timeout','error','blocked','cancel','invalid']){
   const test=fresh({adaptive:true,Worker:FakeWorker});
   test.start();
   const worker=backgroundSocket;
   assert.equal(socket,test.pairing);
   assert.equal(worker.messages[0].url,'ws://localhost:8090/mock-stream');
   assert.equal(worker.messages[0].format,'pcm');
   if(['timeout','error','blocked'].includes(action)){
     if(action==='timeout')runTimer(2000);
     else if(action==='blocked')worker.emit({closed:1006});
     else worker.onerror();
     assert(worker.terminated);
     await socket.onopen();
     assert.equal(socket.message,listen('pcm'));
     socket.onmessage({data:new ArrayBuffer(20+4096)});
     assert.equal(socket.message,'ack:0');
     worker.emit({closed:4002}); // Late startup events cannot stop the fallback.
     assert.equal(toggle.textContent,'Stop Stream');
   }else if(action==='cancel'){
     toggle.click();
     worker.emit({open:true});
     assert.equal(worker.messages.length,1);
     assert.equal(toggle.textContent,'Start Stream');
   }else{
     worker.emit({open:true});
     assert.equal(worker.messages[1],listen('pcm'));
     for(let seq=0;seq<4;seq++)worker.emit({
       samples:new Int16Array(960),sound:true,byteLength:1940,flightMs:10,
       seq,skipped:0,pcMs:seq*10,dispatchMs:0,ageMs:null,decodedAt:clock*1000+2990+seq
     });
     assert.equal(toggle.textContent,'Stop Stream');
     assert.equal(worker.messages.at(-1).consumed,1920);
     probe();beat();
     assert.match(get('#report').textContent,/Web Worker · Longest wait for page 10 ms/);
     assert(!worker.messages.some(m=>typeof m==='string'&&m.startsWith('ack:')));
     if(action==='crash'){
       worker.onerror();
       runTimer(400);await socket.onopen();
       assert.equal(socket.message,listen('resume:pcm'));
       worker.emit({invalid:true});
       assert.equal(socket.readyState,1);
     }else{
       if(action==='invalid')worker.emit({invalid:true});
       else worker.emit({closed:action==='stop'?4001:4002});
       if(action==='disconnect')assertDisconnected();
       else assert.equal(toggle.textContent,'Start Stream');
       assert.equal(test.pairing.readyState,action==='disconnect'?3:1);
       assert.equal(timers.size,0);
     }
   }
   assert(worker.terminated);
   test.close();
 }
 // The module loads on the private page. A missing decoder still selects
 // IMA, while a browser that cannot clone a module keeps Opus on the page.
 for(const action of ['missing','clone','cancel']){
   fetchMode=action==='missing'?'fail':'wait';
   const test=fresh({adaptive:true,Worker:class extends FakeWorker {
     postMessage(data){
       if(data.module && action==='clone')throw Error('Cannot clone WebAssembly.Module');
       super.postMessage(data);
     }
   }});
   const codecs=vm.runInContext('pageCodecs',test.page),load=codecs.loadMusicModule;
   let loading;
   codecs.loadMusicModule=()=>loading=load();
   get('#codec').value='music';
   test.start();
   const worker=backgroundSocket;
   if(action==='missing'){
     await tick();
     assert.equal(worker.messages[0].format,'ima');
     worker.emit({open:true});
     assert.equal(worker.messages[1],listen('ima'));
     assert(!get('#musicNote').hidden);
   }else{
     if(action==='cancel')toggle.click();
     finishLoad();
     await loading;
     await tick();
     if(action==='clone'){
       assert(worker.terminated);
       await socket.onopen();
       assert.equal(socket.message,listen('music'));
     }else{
       assert(worker.terminated && !worker.messages.length);
       assert.equal(socket,test.pairing);
     }
   }
   test.close();
 }
 fetchMode='ok';
 console.log('Worker startup, credit return, crash recovery, cancellation and desktop Stop passed');
}
test().then(startupTests).catch(e=>{console.error(e);process.exitCode=1})
