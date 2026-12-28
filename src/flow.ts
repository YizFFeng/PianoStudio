import {ref,onMounted,onUnmounted} from 'vue'
export const keys=Array.from({length:88},(_,i)=>21+i)
export const black=(n:number)=>[1,3,6,8,10].includes(n%12)
const whites=keys.filter(n=>!black(n))
export const center=(k:number)=>(whites.indexOf(black(k)?k-1:k)+(black(k)?1:.5))/52
export const color=(k:number)=>'hsl('+[194,205,219,239,251,264,278,295,318,338,356,18][k%12]+' 95% 73%)'
export function useFlow(){
 const canvas=ref<HTMLCanvasElement>()
 type Bar={key:number,start:number,end:number,v:number}
 let bars:Bar[]=[],frame=0,last=0
 const down=new Map<number,Bar>()
 function events(list:number[][],lo:string,hi:string){
  const t=performance.now()
  function release(k:number){const bar=down.get(k);if(bar){bar.end=Math.max(t,bar.start+55);down.delete(k)}}
  for(const [k,v] of list){
   if(!k){down.forEach((_,n)=>release(n));continue}
   if(k<21||k>108)continue
   release(k)
   if(v){const bar={key:k,start:t,end:Infinity,v};down.set(k,bar);bars.push(bar)}
  }
  const masks=[BigInt(lo||0),BigInt(hi||0)]
  down.forEach((_,k)=>{if(!(masks[k>>6]&(1n<<BigInt(k%64))))release(k)})
  if(bars.length>512)bars=bars.slice(-512)
 }
 function paint(t:number){
  frame=requestAnimationFrame(paint)
  const c=canvas.value
  if(!c||(!bars.length&&t-last<200))return
  last=t
  const w=c.clientWidth,h=c.clientHeight,d=Math.min(devicePixelRatio,2)
  if(!w||!h)return
  if(c.width!==Math.round(w*d)||c.height!==Math.round(h*d)){c.width=Math.round(w*d);c.height=Math.round(h*d)}
  const ctx=c.getContext('2d')!
  ctx.setTransform(d,0,0,d,0,0);ctx.clearRect(0,0,w,h)

  const speed=h/2700
  bars=bars.filter(b=>t-b.end<2700)
  for(const b of bars){
   const x=center(b.key)*w,width=w/52*(black(b.key)?.58:.82)
   const y=Math.max(-14,h-(t-b.start)*speed-8),bot=Math.min(h,h-(t-b.end)*speed)
   const col=color(b.key)
   ctx.shadowBlur=12;ctx.shadowColor=col
   const g=ctx.createLinearGradient(0,y,0,bot)
   g.addColorStop(0,col);g.addColorStop(1,'white')
   ctx.fillStyle=g;ctx.globalAlpha=.67+.33*b.v/127
   ctx.beginPath();ctx.roundRect(x-width/2,y,width,Math.max(4,bot-y),Math.min(5,width/2));ctx.fill()
   if(b.end===Infinity){
    ctx.globalAlpha=.55;ctx.fillStyle=col;ctx.shadowBlur=20
    ctx.beginPath();ctx.ellipse(x,h,width,4,0,0,Math.PI*2);ctx.fill()
    for(let i=0;i<5;i++){
     const z=((t-b.start+i*122)%610)/610
     ctx.globalAlpha=(1-z)*.85;ctx.fillRect(x+Math.sin(i*5+b.key)*z*28,h-z*63,2,2)
    }
   }
  }
 }
 onMounted(()=>frame=requestAnimationFrame(paint))
 onUnmounted(()=>cancelAnimationFrame(frame))
 return {canvas,events}
}
