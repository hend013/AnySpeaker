// Decode a single 10 ms, 192 kbps CBR Opus frame. Fetch from the private
// page only on demand. Reuse the compiled module, never the decoder state.
let musicModule;
async function loadMusic(){
  if(!musicModule){
    const response=await fetch('opus.wasm?v=1',{cache:'no-store'});
    if(!response.ok)throw Error('Decoder unavailable');
    musicModule=await WebAssembly.compile(await response.arrayBuffer());
  }
  return new MusicDecoder(musicModule);
}
class MusicDecoder {
  constructor(module){
    const w=this.wasm=new WebAssembly.Instance(module).exports;
    this.input=new Uint8Array(w.memory.buffer,w.input(),240);
    this.samples=new Int16Array(w.memory.buffer,w.output(),480*2);
    this.reset();
  }
  reset(){
    if(this.wasm.reset()!==0)throw Error('Opus init failed');
  }
  decode(bytes){
    if(bytes.length!==240 || (bytes[0]&0x9b)!==0x90)throw Error('Unexpected Opus frame');
    this.input.set(bytes);
    if(this.wasm.decode()!==480)throw Error('Invalid Opus frame');
    // Playout copies the samples into its queue before the next packet.
    return this.samples;
  }
}
