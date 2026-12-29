<script setup lang="ts">
import {ref,computed,onMounted,onUnmounted} from 'vue'
import {invoke} from '@tauri-apps/api/core'
import {useFlow,keys,center,black,color} from './flow'
interface Status{
 inputs:string[],outputs:string[],input:string,output:string,defaultDevice:string,
 hz:number,block:number,frames:number,defaultPatch:boolean,loaded:boolean,live:boolean,legato:boolean,hold:number,
 name:string|null,gain:number,peak:number,pedal:boolean,pending:number,key:number,velocity:number,
 shaped:number,low:string,high:string,visuals:number[][],error:string,errors:number,lost:number,
 transport:number,position:number,length:number,gaps:number,selected:string,takes:string[]|null
}
const {canvas,events}=useFlow()
const v=ref<Status>(),mi=ref(''),out=ref(''),hz=ref(48000),block=ref(256),gain=ref(35),hold=ref(0)
const busy=ref(false),settings=ref(false),error=ref(''),takes=ref<string[]>([]),take=ref('')
const playing=computed(()=>v.value?.transport===2),rec=computed(()=>v.value?.transport===1)
type Prefs={mi:string,out:string,hz:number,block:number,gain:number,hold:number,legato:boolean,file:string,connected:boolean,live:boolean,take:string}
const storeKey='piano-studio.integrated.v1'
const notice=ref(''),loading=ref(true)
let saved:Partial<Prefs>={}
function save(p:Partial<Prefs>){
 if(loading.value)return
 Object.assign(saved,p)
 try{localStorage.setItem(storeKey,JSON.stringify(saved))}catch{notice.value='设置未能保存，请检查本地存储'}
}
function selectOutput(){
 save({out:out.value})
 void call(v.value?.loaded?'switch':'rate')
}
function config(){
 save({hz:hz.value,block:block.value})
 if(v.value?.loaded)void call('load')
}
const locked=computed(()=>loading.value||busy.value||playing.value||rec.value)
const pressed=(n:number)=>!!(BigInt((n<64?v.value?.low:v.value?.high)||0)&(1n<<BigInt(n%64)))
const note=(n:number)=>'C C♯ D D♯ E F F♯ G G♯ A A♯ B'.split(' ')[n%12]+(Math.floor(n/12)-1)
function time(frames=0){
 const s=Math.floor(frames/(v.value?.hz||48000))
 return [Math.floor(s/60),s%60].map(x=>String(x).padStart(2,'0')).join(':')
}
function label(name:string){const d=new Date(Number(name.slice(5,-4)));return isNaN(+d)?name:d.toLocaleDateString('zh-CN',{month:'2-digit',day:'2-digit'})+'　'+d.toLocaleTimeString('zh-CN',{hour12:false})}
let timer=0,tail=Promise.resolve(true),polling=false
function call(op:string,b=block.value,name=out.value){
 if(op==='poll'&&(busy.value||polling))return Promise.resolve(false)
 if(op==='poll')polling=true
 else busy.value=true
 const args={op,name,hz:hz.value,b}
 const work=async()=>{
  try{
   const s=await invoke<Status>('action',args)
   const was=rec.value
   v.value=s;error.value=s.error
   events(s.visuals,s.low,s.high)
   if(s.takes){takes.value=s.takes;if(op!=='stop'||!s.takes.includes(take.value))take.value=s.selected}
   if(was&&!rec.value&&!s.takes)void call('takes')
   if(!mi.value&&!saved.mi)mi.value=s.inputs[0]||''
   if(!out.value&&!saved.out)out.value=(op==='init'?s.defaultDevice:'')||s.outputs[0]||''
   if(op==='rate'&&s.defaultDevice)hz.value=Number(s.defaultDevice)
   if(op==='init'){hold.value=s.hold;gain.value=s.gain}
   if(['init','load','switch'].includes(op)&&s.loaded){
    hz.value=s.hz;out.value=s.output;block.value=s.block
   }
   if(!s.error&&op!=='poll'){
    if(op==='connect')save({mi:name,connected:true})
    if(op==='stop')save({live:false})
    if(op==='disconnect')save({connected:false,live:false})
    if(op==='start')save({live:true,connected:true,mi:mi.value,out:out.value,hz:hz.value,block:block.value})
    if(op==='switch'||op==='rate')save({hz:hz.value})
    if(op==='import'||op==='restore'){notice.value='';save({file:op==='import'?name:''})}
    if(op==='finish')save({take:s.selected})
    if(op==='load')save({out:s.output,hz:s.hz,block:s.block})
   }
   return !s.error
  }catch(e){error.value=String(e);return false}finally{if(op==='poll')polling=false;else if(tail===current)busy.value=false}
 }
 const current:Promise<boolean>=tail.then(work)
 tail=current
 return current
}
async function prepare(){
 if(v.value?.loaded)return true
 if(!v.value?.name&&!v.value?.defaultPatch){
  await pick()
  if(!v.value?.name)return false
 }
 return call('load')
}
async function start(){
 if(!v.value?.input&&!(await call('connect',0,mi.value)))return
 if(await prepare()&&await call('start'))settings.value=false
}
async function preview(){if(playing.value){await call('finish');return}if(await prepare())await call('preview',0,take.value)}
async function pick(){
 busy.value=true
 try{const path=await invoke<string|null>('pick_sfz');if(path)await call('import',0,path)}catch(e){error.value=String(e)}finally{busy.value=false}
}
async function init(reset=false){
 loading.value=true
 try{
  notice.value=''
  if(reset){
   if(!await call('reset'))return
   saved={}
   localStorage.removeItem(storeKey)
   mi.value='';out.value='';block.value=256;hz.value=48000
  }else{
   try{const data=JSON.parse(localStorage.getItem(storeKey)||'{}')
    if(data&&typeof data==='object')saved=data
   }catch{notice.value='读取设置失败，暂用默认值'}
  }
  if(!await call('init'))return
  const s=v.value!
  const p=saved
  mi.value=p.mi||s.inputs[0]||''
  out.value=p.out||s.defaultDevice||s.outputs[0]||''
  const missing=(!!mi.value&&!s.inputs.includes(mi.value))||(!!out.value&&!s.outputs.includes(out.value))
  if([0,128,256,512].includes(p.block??-1))block.value=p.block!
  if(p.hz&&p.hz>=8000&&p.hz<=384000)hz.value=p.hz
  else if(s.outputs.includes(out.value))await call('rate')
  if(p.take&&takes.value.includes(p.take))take.value=p.take
  if(typeof p.gain==='number'&&Number.isInteger(p.gain)&&p.gain>=0&&p.gain<=100)gain.value=p.gain
  if(typeof p.hold==='number'&&Number.isInteger(p.hold)&&p.hold>=0&&p.hold<=3000)hold.value=p.hold
  await call('gain',gain.value)
  await call('hold',hold.value)
  await call('mode',p.legato===false?0:1)
  if(p.file&&!await call('import',0,p.file)){notice.value='上次的 SFZ 无法加载，请重新选择或清除导入';return}
  if(missing){notice.value='上次设备未连接，请在设置里选择设备';return}
  if(p.connected&&mi.value&&!await call('connect',0,mi.value))return
  if(p.live&&v.value?.input&&out.value)await start()
 }catch(e){notice.value=String(e)}finally{loading.value=false}
}
onMounted(async()=>{await init();timer=window.setInterval(()=>call('poll'),25)})
onUnmounted(()=>clearInterval(timer))
</script>
<template>
<header>
<strong><svg width="32" height="32" viewBox="0 0 32 32" fill="none" stroke-width="5" stroke-linecap="round"><path stroke="#71e6ff" d="M5 13v12"/><path stroke="#9d9bff" d="M15 4v20"/><path stroke="#fa96c4" d="M25 9v9"/></svg>Piano Studio</strong>
<span class="device"><i :class="{lit:v?.input}"></i>{{v?.input||mi||'未检测到 MIDI'}}</span>
<div class="spacer"></div>
<button :disabled="loading" @click="settings=true">设置</button>
<button class="primary" @click="v?.live?call('stop'):start()" :disabled="locked||(!v?.live&&(!mi||!out))">{{v?.live?'■　停止演奏':'▶　开始演奏'}}</button>
</header>
<main :inert="loading">
<section class="tools">
<div class="pair"><button :disabled="busy||playing" :aria-pressed="v?.legato===false" @click="save({legato:false});call('mode',0)">经典触键</button><button :disabled="busy||playing" :aria-pressed="v?.legato" @click="save({legato:true});call('mode',1)">柔和连奏</button></div>
<label v-if="v?.legato===false" class="duration">松键延音<input type="range" min="0" max="3000" step="50" v-model.number="hold" @input="save({hold});call('hold',hold)"><span>{{hold?hold+' ms':'仅踏板'}}</span></label>
<div class="spacer"></div>
<label class="volume" :title="playing?'预览按录制时的音量播放':'演奏音量'">音量<input type="range" v-model.number="gain" :disabled="playing" @input="save({gain});call('gain',gain)">{{gain}}%</label>
</section>
<section class="deck">
<button class="record" :class="{active:rec}" :disabled="busy||playing||!v?.live" @click="call(rec?'finish':'record')"><i></i>{{rec?'结束录制':'开始录制'}}</button>
<time :class="{red:rec}">{{time(v?.position)}}</time>
<div class="wave">
<em v-for="n in 42" :style="{height:(4+Math.abs(Math.sin(n*.61)*Math.cos(n*.31))*Math.min(31,(v?.peak||0)/3100))+'px'}"></em>
<div v-if="playing&&v?.length" :style="{width:v.position/v.length*100+'%'}"></div>
</div>
<small v-if="playing">{{time(v?.length)}}</small>
<select aria-label="录音列表" v-model="take" @change="save({take})" :disabled="locked||!takes.length"><option v-if="!takes.length" value="">暂无录音</option><option v-for="t in takes" :value="t">{{label(t)}}</option></select>
<button :disabled="rec||busy||!take||!out" @click="preview">{{playing?'■　停止预览':'▶　预览播放'}}</button>
</section>
<section class="stage">
<div class="sky">
<div class="octave" v-for="k in keys.filter(k=>k%12===0)" :style="{left:center(k)*100+'%'}"></div>
<canvas ref="canvas"></canvas>
<div class="hint" v-if="!v?.live&&!playing">{{mi?'点击「开始演奏」，按下琴键':'连接 MIDI 设备后开始演奏'}}</div>
<div class="meta"><span :class="{red:rec}">{{rec?'● 正在录制':playing?'正在预览 · 原录音音量':v?.live?'● 演奏中':'待演奏'}}</span><span>{{v?.name||(v?.defaultPatch?'默认映射 · 88 键':'请导入本地 SFZ')}}</span></div>
</div>
<div class="piano">
<div v-for="k in keys" :class="{black:black(k),hit:pressed(k)}" :style="{left:center(k)*100+'%','--tone':color(k)}"><small v-if="k%12===0">{{note(k)}}</small></div>
</div>
</section>
<footer>
<b>{{v?.key?note(v.key):'—'}}</b><span>力度 {{v?.velocity||0}} {{v?.legato?'→ '+v.shaped:''}}</span>
<span>{{v?.pedal?'踏板已踩下':'延音 '+(v?.pending||0)+' 键'}}</span>
<div class="spacer"></div>
<span v-if="error||notice||v?.gaps" class="red">{{error||notice||'预览缓冲不足 '+v?.gaps+' 次'}}</span>
<span v-else>{{v?.loaded?hz+' Hz　·　'+v.frames+' 帧':out||'未检测到输出设备'}}</span>
<button @click="call('panic')">全部静音</button>
</footer>
</main>
<div class="scrim" v-if="settings" @click.self="settings=false" @keydown.esc="settings=false">
<article :inert="loading">
<div><strong>设置</strong><button :disabled="locked" @click="init(true)">重置默认</button><div class="spacer"></div><button @click="settings=false">完成</button></div>
<label>MIDI 输入</label><div><select v-model="mi" @change="notice='';save({mi})" :disabled="!!v?.input||locked"><option v-if="mi&&!v?.inputs.includes(mi)" disabled :value="mi">{{mi}}（未连接）</option><option v-for="i in v?.inputs">{{i}}</option></select><button v-if="v?.input" :disabled="locked" @click="call('disconnect')">断开连接</button></div>
<label>音频输出 · WASAPI</label><select v-model="out" :disabled="locked" @change="notice='';selectOutput()"><option v-if="out&&!v?.outputs.includes(out)" disabled :value="out">{{out}}（未连接）</option><option v-for="o in v?.outputs">{{o}}</option></select>
<label>采样率 / 请求缓冲</label>
<div><select v-model.number="hz" :disabled="locked" @change="config"><option v-for="h in [...new Set([44100,48000,hz])]" :value="h">{{h}} Hz</option></select><select v-model.number="block" :disabled="locked" @change="config"><option v-for="n in [128,256,512,0]" :value="n">{{n?n+' 帧':'系统默认'}}</option></select></div>
<label>音色 · {{v?.name||(v?.defaultPatch?'默认映射':'未选择')}}</label>
<div><button :disabled="locked" @click="pick">导入本地 SFZ</button><button v-if="v?.name||saved.file" :disabled="locked" @click="call('restore')">清除导入</button></div>
<p>设置自动保存。请保留导入音色及其采样文件。</p>
<p v-if="v?.errors||v?.lost">音频错误 {{v.errors}}　·　队列溢出 {{v.lost}}</p>
<span class="red">{{error||notice}}</span>
</article></div>
</template>
