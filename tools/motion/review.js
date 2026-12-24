import {chromium} from 'playwright-core'
import {writeFile,readFile} from 'node:fs/promises'
import assert from 'node:assert/strict'

const browser=await chromium.launch({executablePath:process.env.CHROME,args:['--enable-unsafe-swiftshader','--use-angle=swiftshader']})
const page=await browser.newPage({viewport:{width:1120,height:878}})
const errors=[]
page.on('pageerror',e=>{console.error(e);errors.push(e.message)})
page.on('console',m=>{if(m.type()==='error'||m.type()==='warning')console.log(m.text().slice(0,300))})
page.setDefaultTimeout(12000)
try{
 await page.goto('http://127.0.0.1:'+(process.env.PORT||4173))
 await page.waitForSelector('#player:not([hidden])')
 await page.click('#expand')
 await page.addStyleTag({content:'.tools,#hint{display:none!important}'})
 for(const slug of ['bodyweight-squat','seated-cable-rows','dumbbell-bench-press']){
   const meta=JSON.parse(await readFile('animations/'+slug+'.json'))
   await page.evaluate(slug=>document.querySelector('#list [value="'+slug+'"]').click(),slug)
   await page.waitForSelector('#player:not([hidden])')
   const labels=['Inicio', 'Mitad', 'Extremo']
   const frames=[0, Math.round(meta.phases[0].to_s*15),Math.round(meta.phases[0].to_s*30)]
   const shots=[]
   for(const degrees of [0,90]){
     await page.click('#angles [value="'+degrees+'"]')
     for(const f of frames){
       await page.evaluate(async f=>{
         const el=document.querySelector('#timeline')
         el.value=f;el.dispatchEvent(new Event('input'))
         await new Promise(done=>requestAnimationFrame(()=>requestAnimationFrame(done)))
       },f)
       const shot=await page.locator('#canvas').screenshot()
       shots.push(shot.toString('base64'))
     }
   }
   const data=await page.evaluate(async ({shots,labels,frames})=>{
    const out=document.createElement('canvas')
    out.width=2400; out.height=1070
    const c=out.getContext('2d')
    c.fillStyle='#14171d';c.fillRect(0,0,2400,1070)
    c.fillStyle='white';c.font='bold 35px system-ui'
    c.fillText(document.querySelector('h1').textContent,32,53)
    c.font='22px system-ui';c.fillText('Myos    /    Mujer + varón    /    30 fps',1900,51)
    for(const [i,src] of shots.entries()){
      const im=new Image()
      im.src='data:image/png;base64,'+src
      await im.decode()
      const x=i%3*800,y=80+Math.floor(i/3)*495
      c.drawImage(im,0,0,im.width,im.height,x+4,y+4,792,440)
      c.fillStyle='#9cdde0';c.font='21px system-ui'
      c.fillText((i<3?'Frente':'Perfil')+'    /    '+labels[i%3]+'    /    '+(frames[i%3]/30).toFixed(2)+' s',x+25,y+474)
    }
    return out.toDataURL().split(',')[1]
   },{shots,labels,frames})
   await writeFile('review/'+slug+'.png',Buffer.from(data,'base64'))
   console.log(slug)
 }
 assert.deepEqual(errors,[])
}finally{await browser.close()}
