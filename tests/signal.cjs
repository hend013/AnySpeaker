// Exercise the actual GStreamer encoder and the phone's JS decoder and scheduler.
// Deliver the same stereo test signal in multiple packet formats.
const fs=require('node:fs'),assert=require('node:assert/strict');
const web=fs.readFileSync('src/player.html','utf8');
const decode=Function(web.slice(web.indexOf('const steps='),web.indexOf('function acknowledge('))+'\nreturn decodeIMA;')();
const Player=Function(fs.readFileSync('src/playout.js','utf8')+'\nreturn Playout;')();
const original=fs.readFileSync(process.argv[2]),compressed=fs.readFileSync(process.argv[3]);
const size=Number(process.argv[4]),n=size-7;
const video=size===512,quantum=video?512:1024,header=video?24:20;
assert.equal(compressed.length,size*480);
assert.equal(original.length,n*4*480);
for(const preset of (video?[48]:[125,190]))for(const mode of ['ima','pcm']){
 const l=new Float32Array(quantum),r=new Float32Array(quantum);
 let cursor=0,energy=0,noise=0,lastEnd=0,blocks=0;
 const ctx={currentTime:0,sampleRate:48000,
  createBuffer(){return {getChannelData:c=>c?r:l}},
  createBufferSource(){return {connect(){},stop(){},start(at,offset,duration){
    if(lastEnd)assert(Math.abs(lastEnd-at)<1e-8);
    const count=duration?Math.round(duration*48000):quantum;
    lastEnd=at+count/48000;blocks++;
    for(let i=0;i<count;i++,cursor++){
     if(cursor<1024)continue;
     const left=original.readInt16LE(cursor*4)/32768,right=original.readInt16LE(cursor*4+2)/32768;
     energy+=left*left+right*right;
     noise+=(l[i]-left)**2+(r[i]-right)**2;
    }
    this.onended()
  }}}
 };
 const p=new Player(ctx,preset);
 for(let j=0;j<480;j++){
  const packet=new ArrayBuffer(header+size);
  new Uint8Array(packet,header).set(compressed.subarray(j*size,(j+1)*size));
  const samples=mode==='ima'?decode(packet,header):new Int16Array(original.buffer,original.byteOffset+j*n*4,n*2);
  const t=j*n/48000;
  // Measure sample fidelity at unity speed. Space Smooth bursts far enough
  // apart to avoid intentionally changing the playout rate.
  const period=preset===190?220:100;
  ctx.currentTime=Math.max(ctx.currentTime,t+(j%period===50?(video?.018:.085):0));
  p.push(samples,Math.floor(t*1000),0,ctx.currentTime*1000)
 }
 const snr=10*Math.log10(energy/noise);
 console.log(mode,preset,'ms stereo signal',cursor,'frames',blocks,'blocks',snr.toFixed(2),'dB SNR',p.gaps,'gaps');
 assert.equal(p.discarded,0);assert.equal(p.gaps,0);assert(cursor>=480*n-quantum-1);
 if(mode==='pcm')assert.equal(noise,0);else assert(snr>25)
}
