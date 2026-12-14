// Exercise GStreamer's stereo Opus packets with the exact phone decoder.
const fs=require('node:fs'), assert=require('node:assert/strict');
const {execFileSync}=require('node:child_process');
const Decoder=Function(fs.readFileSync('src/music.js','utf8')+'\nreturn MusicDecoder')();
const moduleBytes=fs.readFileSync('assets/opus.wasm');
const compiled=new WebAssembly.Module(moduleBytes);
assert.deepEqual(WebAssembly.Module.imports(compiled),[]);
const decoder=new Decoder(compiled);
const spec=fs.readFileSync('src/media.rs','utf8').match(/"music" => "(opusenc [^"]+)"/)[1];
// The two mono test generators have no position metadata. Assign FL/FR
// so opusenc receives the same channel map as the desktop monitor.
const wire=execFileSync('gst-launch-1.0',('-q interleave name=s ! '+
  'capssetter caps=audio/x-raw,channel-mask=(bitmask)0x3 ! audioconvert ! '+
  'audio/x-raw,format=S16LE,layout=interleaved,rate=48000,channels=2,channel-mask=(bitmask)0x3 ! '+spec+
  'fdsink fd=1 '+[440,997].map((hz,ch)=>
  'audiotestsrc wave=sine volume=0.5 freq='+hz+' samplesperbuffer=480 num-buffers=500 ! '+
  'audio/x-raw,rate=48000,channels=1 ! queue ! s.sink_'+ch).join(' ')).trim().split(/\s+/));
assert.equal(wire.length%240,0);
assert(wire.length>=500*240 && wire.length<=501*240);
const samples=new Int16Array(wire.length/240*960);
for(let i=0;i<wire.length;i+=240){
 const block=decoder.decode(wire.subarray(i,i+240));
 assert.equal(block.length,960);
 samples.set(block,i*4);
}
decoder.reset();
assert.deepEqual(decoder.decode(wire.subarray(0,240)),samples.subarray(0,960));
assert.throws(()=>decoder.decode(wire.subarray(0,239)));
assert.throws(()=>decoder.decode(new Uint8Array(240)));
assert.equal(decoder.wasm.memory.buffer.byteLength,262144);
// Measure the fraction of energy in each intended tone, independent of phase.
for(const [ch,hz] of [440,997].entries()){
 let energy=0,s=0,c=0;
 for(let i=0;i<48000;i++){
   const x=samples[2*(i+48000)+ch]/32768, phase=2*Math.PI*hz*i/48000;
   energy+=x*x;s+=x*Math.sin(phase);c+=x*Math.cos(phase);
 }
 const fraction=2*(s*s+c*c)/(energy*48000);
 assert(fraction>.99 && energy/48000>.09 && energy/48000<.16);
 console.log('Music channel',ch+1,hz+' Hz, tone energy',(100*fraction).toFixed(3)+'%');
}
console.log('192 kbps, 10 ms stereo Opus, bounded memory, packet validation and reset passed');
