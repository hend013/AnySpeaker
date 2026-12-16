// Use the actual GStreamer FLAC encoder and the browser decoder. Compare
// samples exactly, including separate channels, side channels and low bits.
const fs=require('node:fs'),path=require('node:path'),assert=require('node:assert/strict');
const {execFileSync}=require('node:child_process');
const { FlacDecoder, decodePCM24, Playout } = require('./player-source.cjs');
const folder=process.argv[2],input=path.join(folder,'samples.raw');
const blocks=168,raw=Buffer.alloc(blocks*4096);
let seed=123;
function noise(){
  seed=(Math.imul(seed,1664525)+1013904223)>>>0;
  return (seed>>>16)-32768;
}
for(let i=0;i<blocks*1024;i++){
  const a=Math.round(24000*Math.sin(2*Math.PI*440*i/48000));
  const b=Math.round(15000*Math.sin(2*Math.PI*997*i/48000));
  const pair=[[0,0],[a,a],[a,b],[a,-a],[noise(),noise()],[a&~255,b&~31],
    [a,a+1],[a+1,a],[32767,-32768],[a,b>>12],[a,a+(b>>8)],[(i%1024)-512,17]][(i>>10)%12];
  raw.writeInt16LE(pair[0],4*i);raw.writeInt16LE(pair[1],4*i+2);
}
fs.writeFileSync(input,raw);
execFileSync('gst-launch-1.0',['-q','filesrc','location='+input,'!','rawaudioparse','sample-rate=48000',
  'num-channels=2','pcm-format=s16le','!','flacenc','blocksize=1024','!','multifilesink',
  'location='+path.join(folder,'packet-%05d')]);
const packets=fs.readdirSync(folder).filter(name=>name.startsWith('packet-')).sort()
 .map(name=>fs.readFileSync(path.join(folder,name))).filter(b=>b[0]===255 && b[1]===248);
assert.equal(packets.length,blocks);
const decoder=new FlacDecoder();
// Check all Rice widths and offsets, including reads that require a second
// window, and make sure the two checksum bytes stay outside the payload.
decoder.data=Buffer.from('719af3c52bff00','hex');
decoder.end=(decoder.data.length-2)*8;
const bits=Array.from(decoder.data,b=>b.toString(2).padStart(8,'0')).join('');
for(let width=0;width<=31;width++)for(let offset=0;offset<8;offset++){
  const start=decoder.pos=offset;
  assert.equal(decoder.bits(width),parseInt(bits.slice(start,start+width),2)||0);
  assert.equal(decoder.pos,start+width);
}
decoder.pos=decoder.end-1;
assert.equal(decoder.bits(1),1);
assert.throws(()=>decoder.bits(1),/Truncated/);
let bytes=0;
for(const [i,frame] of packets.entries()){
  const samples=decoder.decode(frame);
  assert.deepEqual(Buffer.from(samples.buffer),raw.subarray(i*4096,(i+1)*4096),'FLAC frame '+i);
  bytes+=frame.length;
}
const broken=Buffer.from(packets[2]);
broken[8]^=1;
assert.throws(()=>decoder.decode(broken),/checksum/);
assert.throws(()=>decoder.decode(packets[2].subarray(0,6)));
assert.deepEqual(Buffer.from(decoder.decode(packets[153]).buffer),raw.subarray(153*4096,154*4096));
console.log('FLAC',blocks*1024,'stereo frames identical,',bytes,'bytes vs',raw.length,'raw');

// Verify 24-bit values all the way through the float ring to Web Audio at
// unity speed, after the short startup fade. An Int16 ring would lose the LSBs.
const packed=Buffer.alloc(1024*6),values=[-8388608,-65537,-257,-1,0,1,255,256,65537,8388607];
for(let i=0;i<2048;i++)packed.writeIntLE(values[i%values.length],3*i,3);
const decoded=decodePCM24(packed);
const short=decodePCM24(packed.subarray(0,6),decoded);
assert.equal(short.length,2);
assert.equal(decodePCM24(packed.subarray(6,12),short),short);
assert.deepEqual(Array.from(short),[values[2]/256,values[3]/256]);
assert.throws(()=>decodePCM24(packed.subarray(1),decoded));
let played=0;
const ctx={currentTime:0,sampleRate:48000,
 createBuffer(){const channels=[new Float32Array(1024),new Float32Array(1024)];return {getChannelData:c=>channels[c]}},
 createBufferSource(){return {connect(){},start(){
   for(let i=128;i<1024;i++)for(let c=0;c<2;c++){
     assert.equal(this.buffer.getChannelData(c)[i]*8388608,values[(i*2+c)%values.length]);
   }
   played++;
 }}}};
const player=new Playout(ctx,190);
for(let i=0;i<20;i++){
  ctx.currentTime=i*1024/48000;
  player.push(decoded,Math.round(ctx.currentTime*1000),0,ctx.currentTime*1000);
}
assert(played>=18);
assert.equal(player.gaps,0);
console.log('PCM24 full-scale and least-significant bits preserved in both Web Audio channels');
