// Playout uses signed 16-bit units. Float32 holds every 24-bit sample exactly
// in those units, including the low byte, until the final Web Audio render.
function decodePCM24(bytes,reuse){
  if(!bytes.length || bytes.length%6 || bytes.length>48000*6)throw Error('Invalid PCM24');
  const n=bytes.length/3;
  const out=reuse?.length===n ? reuse : new Float32Array(n);
  for(let i=0,j=0;i<bytes.length;i+=3){
    const signed=(bytes[i]<<8)|(bytes[i+1]<<16)|(bytes[i+2]<<24);
    out[j++]=signed/65536;
  }
  return out;
}

// Decode just the server's FLAC profile (RFC 9639 section 9). Each WebSocket
// message contains one independent 1024-sample, 48 kHz, 16-bit stereo frame.
// No file headers, browser media codecs or secure-context APIs are needed.
class FlacDecoder {
  constructor(){
    this.a=new Int32Array(1024);
    this.b=new Int32Array(1024);
    this.out=new Int16Array(2048);
    this.coeffs=new Int32Array(32);
    // Precompute the eight CRC-16 bit steps for each possible input byte.
    this.crc=new Uint16Array(256);
    for(let i=0;i<256;i++){
      let c=i<<8;
      for(let j=0;j<8;j++)c=(c<<1)^(c&0x8000?0x8005:0);
      this.crc[i]=c;
    }
  }

  bits(n){
    if(this.pos+n>this.end)throw Error('Truncated FLAC frame');
    if(!n)return 0;
    // A 24-bit window covers any 17-bit stereo sample even at bit offset
    // seven. The two CRC bytes provide lookahead at the end of the frame.
    // Only wider Rice values need a separate read for the high bits.
    let high=0;
    if(n>17){
      high=this.bits(n-16)<<16;
      n=16;
    }
    const i=this.pos>>3,offset=this.pos&7;
    const word=(this.data[i]<<24)|(this.data[i+1]<<16)|(this.data[i+2]<<8);
    this.pos+=n;
    return high|((word<<offset)>>>(32-n));
  }

  signed(n){
    if(!n)return 0;
    const shift=32-n;
    return (this.bits(n)<<shift)>>shift;
  }

  unary(){
    let zeros=0;
    while(!this.bits(1))zeros++;
    return zeros;
  }

  residuals(samples,order){
    const method=this.bits(2),parts=1<<this.bits(4);
    const size=1024/parts;
    if(method>1 || parts>1024 || size<order)throw Error('Invalid FLAC residuals');
    const width=4+method;
    for(let part=0,i=order;part<parts;part++){
      const k=this.bits(width),end=(part+1)*size;
      if(k===(1<<width)-1){
        const raw=this.bits(5);
        while(i<end)samples[i++]=this.signed(raw);
      }else{
        const scale=2**k;
        while(i<end){
          const folded=this.unary()*scale+this.bits(k);
          if(folded>0xffffffff)throw Error('Invalid Rice value');
          samples[i++]=(folded>>>1)^-(folded&1);
        }
      }
    }
  }

  subframe(samples,depth){
    if(this.bits(1))throw Error('Invalid FLAC subframe');
    const type=this.bits(6),wasted=this.bits(1)?this.unary()+1:0;
    depth-=wasted;
    if(depth<=0)throw Error('Invalid FLAC sample depth');
    if(type===0){
      samples.fill(this.signed(depth));
    }else if(type===1){
      for(let i=0;i<1024;i++)samples[i]=this.signed(depth);
    }else{
      const lpc=type>=32;
      if(!lpc && (type<8 || type>12))throw Error('Unknown FLAC predictor');
      const order=lpc?type-31:type-8;
      for(let i=0;i<order;i++)samples[i]=this.signed(depth);
      if(lpc){
        const precision=this.bits(4)+1,shift=this.signed(5);
        if(precision>15 || shift<0)throw Error('Invalid FLAC predictor');
        for(let i=0;i<order;i++)this.coeffs[i]=this.signed(precision);
        this.residuals(samples,order);
        // LPC sums can exceed 32 bits. Keep the prediction in JS numbers.
        const divisor=2**shift;
        for(let i=order;i<1024;i++){
          let sum=0;
          for(let j=0;j<order;j++)sum+=this.coeffs[j]*samples[i-j-1];
          samples[i]+=Math.floor(sum/divisor);
        }
      }else{
        this.residuals(samples,order);
        for(let i=order;i<1024;i++){
          switch(order){
            case 1:samples[i]+=samples[i-1];break;
            case 2:samples[i]+=2*samples[i-1]-samples[i-2];break;
            case 3:samples[i]+=3*(samples[i-1]-samples[i-2])+samples[i-3];break;
            case 4:samples[i]+=4*(samples[i-1]+samples[i-3])-6*samples[i-2]-samples[i-4];break;
          }
        }
      }
    }
    if(wasted)for(let i=0;i<1024;i++)samples[i]<<=wasted;
  }

  decode(data){
    if(data.length<10 || data.length>8192 || data[0]!==255 || data[1]!==248 ||
       data[2]!==0xaa || (data[3]&15)!==8)throw Error('Unsupported FLAC frame');
    const channels=data[3]>>4;
    if(![1,8,9,10].includes(channels))throw Error('Invalid FLAC channels');
    let crc=0;
    for(let i=0;i<data.length;i++)crc=((crc<<8)^this.crc[(crc>>>8)^data[i]])&0xffff;
    if(crc)throw Error('FLAC checksum failed');
    // Skip the UTF-8 coded frame number and header checksum.
    const lead=Math.clz32((~data[4]&255)<<24);
    if(lead===1 || lead>6)throw Error('Invalid FLAC frame number');
    for(let i=1;i<lead;i++)if((data[4+i]&192)!==128)throw Error('Invalid FLAC frame number');
    this.data=data;
    this.pos=(5+Math.max(1,lead))*8;
    this.end=(data.length-2)*8;
    this.subframe(this.a,channels===9?17:16);
    this.subframe(this.b,channels===8 || channels===10?17:16);
    if(this.end-this.pos>7 || this.bits(this.end-this.pos))throw Error('Invalid FLAC padding');
    for(let i=0;i<1024;i++){
      let left=this.a[i],right=this.b[i];
      if(channels===8)right=left-right;
      if(channels===9)left+=right;
      if(channels===10){
        left+=(right+1)>>1;
        right=left-right;
      }
      if(left<-32768 || left>32767 || right<-32768 || right>32767)throw Error('Invalid FLAC sample');
      this.out[2*i]=left;
      this.out[2*i+1]=right;
    }
    return this.out;
  }
}
