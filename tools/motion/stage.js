import * as T from 'three'
import { GLTFLoader } from 'three/addons/loaders/GLTFLoader.js'
import { OrbitControls } from 'three/addons/controls/OrbitControls.js'

const $ = id=>document.getElementById(id)

// A removable graphic layer in bind-space. The two GLBs stay neutral.
function outfit(material, female) {
  const enabled = { value: 0 }
  material.userData.outfit = enabled
  material.onBeforeCompile = program => {
    program.uniforms.outfit = enabled
    program.uniforms.cropTop = {value:female?1:0}
    program.vertexShader = 'varying vec3 rest;\n' + program.vertexShader.replace(
      '#include <begin_vertex>', '#include <begin_vertex>\nrest = position;')
    program.fragmentShader = 'varying vec3 rest; uniform float outfit, cropTop;\n' +
      program.fragmentShader.replace('#include <color_fragment>', `
        #include <color_fragment>
        float x=abs(rest.x), h=rest.y, z=rest.z;
        float waist=1.013+0.014*cropTop-0.012*smoothstep(0.0,0.12,z);
        float hem=0.732+0.035*cropTop+0.036*smoothstep(.10,.21,x);
        float shorts=min(min(waist-h,h-hem),.24-x);
        float width=0.107+0.070*(1.0-smoothstep(1.25,1.405,h));
        float strap=width-x;
        float neckline=1.384+0.139*smoothstep(0.0,.086,x);
        float top=min(min(h-1.218,neckline-h),strap);
        float ankle=0.09-h-0.03*smoothstep(0.03,0.18,z);
        float panel=max(max(shorts,ankle),mix(-1.0,top,cropTop));
        float aa=max(.0005, fwidth(panel));
        vec3 fabric=vec3(.052,.072,.105);
        float band=max(1.0-smoothstep(.019,.021,waist-h),
                       cropTop*(1.0-smoothstep(.015,.018,h-1.218))*step(1.21,h));
        fabric*=mix(1.0,.58,band);
        float seam=abs(panel-.006);
        fabric+=vec3(.045,.065,.083)*(1.0-smoothstep(.0008,.0008+aa,seam));
        diffuseColor.rgb=mix(diffuseColor.rgb,fabric,abs(outfit)*smoothstep(-aa,aa,panel));
      `)
  }
}

function ground() {
  // Soft contact shadows and turntable marks, generated locally.
  const surface = document.createElement('canvas')
  surface.width=surface.height=1024
  const ctx=surface.getContext('2d')
  ctx.translate(512,512)
  for (let i=0;i<80;i++) {
    ctx.rotate(Math.PI/40)
    ctx.fillStyle=i%5?'#ccd8ef55':'#ccd8ef99'
    ctx.fillRect(-1,441,2,i%5?7:16)
  }
  ctx.strokeStyle='#bdcbe75c'
  ctx.lineWidth=2
  ctx.beginPath()
  ctx.arc(0,0,427,0,Math.PI*2)
  ctx.stroke()
  function shade(x,y,w,h,alpha){
    ctx.save()
    ctx.translate(x,y)
    ctx.scale(w,h)
    const grad=ctx.createRadialGradient(0,0,0,0,0,1)
    grad.addColorStop(0,'rgba(0,3,12,'+alpha+')')
    grad.addColorStop(1,'rgba(0,3,12,0)')
    ctx.fillStyle=grad
    ctx.fillRect(-1,-1,2,2)
    ctx.restore()
  }
  shade(0,0,430,370,.65)
  for(const x of [-112,112]) shade(x,55,100,195,.98)
  const plane = new T.Mesh(new T.PlaneGeometry(1.22,1.22),new T.MeshBasicMaterial({
    map:new T.CanvasTexture(surface),transparent:true,depthWrite:false,side:T.DoubleSide}))
  plane.rotation.x=-Math.PI/2
  return plane
}

export async function stage(select,hover){
  const canvas=$('canvas')
  const renderer = new T.WebGLRenderer({canvas,alpha:true,antialias:true})
  renderer.setPixelRatio(Math.min(window.devicePixelRatio,2))
  const scene = new T.Scene()
  const camera = new T.OrthographicCamera(-1,1,1,-1,.01,40)
  const orbit = camera.clone()
  const controls=new OrbitControls(orbit,canvas)
  controls.enablePan=true
  controls.screenSpacePanning=true
  controls.maxPolarAngle=Math.PI*.56
  controls.minPolarAngle=.26
  controls.minZoom=.6
  controls.maxZoom=6
  controls.rotateSpeed=.7
  scene.add(new T.HemisphereLight(0xe6edff,0x918ea0,.89))
  for (const [x,y,z,color,intensity] of [[-4,5,3,0xfff5e9,2.34],[4,3,-3,0xc0ddff,2.8],[-3,2,-4,0xfff6ed,1.7],[3,1,4,0xc4d9ff,.46]]){
    const light=new T.DirectionalLight(color,intensity)
    light.position.set(x,y,z)
    scene.add(light)
  }
  const loader=new GLTFLoader()
  const models=await Promise.all(['models','review/v1'].flatMap(folder=>['female','male'].map(async sex=>{
    const gltf=await loader.loadAsync(folder+'/character_'+sex+'.glb')
    const root=new T.Group()
    const mesh=gltf.scene
    const skeleton=new T.SkeletonHelper(mesh)
    skeleton.material.depthTest=false
    skeleton.material.transparent=true
    skeleton.material.vertexColors=false
    skeleton.material.color.set(0x8ffaff)
    skeleton.renderOrder=10
    root.add(mesh,ground())
    scene.add(root,skeleton)
    const parts=[]
    mesh.traverse(obj=>{
      if(obj.isMesh){
        // Animated parts can move outside the bounds cached at their initial pose.
        if(obj.isSkinnedMesh)obj.frustumCulled=false
        outfit(obj.material,sex==='female')
        parts.push(obj)
      }
    })
    return {sex,root,parts,skeleton,mesh,old:folder!=='models'}
  })))
  const tree=(node,depth=0)=>'  '.repeat(depth)+node.name+'\n'+node.children.filter(n=>n.isBone).map(n=>tree(n,depth+1)).join('')
  $('tree').textContent=tree(models[0].mesh.getObjectByName('hips'))
  let both=true, frame=0
  // Load reusable props once. The clip has no geometry; its track names are
  // resolved against the two independent skeletons and the equipment nodes.
  const assets=new Map()
  function load(url){
    if(!assets.has(url)) assets.set(url,loader.loadAsync(url))
    return assets.get(url)
  }
  let motion=null, requested, bindings=[], seconds=0, playing=false, previous=0
  const labels={down:'Bajada',up:'Subida',hold:'Pausa',reset:'Reinicio',pull:'Tirón',return:'Regreso'}
  const dimensions={
    'bodyweight-squat':[.89,.15,2.04,1.22],
    'seated-cable-rows':[.69,.67,1.69,2.14],
    'dumbbell-bench-press':[.58,-.12,1.93,2.19]
  }
  function seek(t){
    if(!motion)return
    seconds=Math.min(motion.duration_s,Math.max(0,t))
    for(const [target,sampler] of bindings)target.fromArray(sampler.evaluate(seconds))
    const f=Math.round(seconds*motion.fps)
    $('timeline').value=f
    $('time').textContent=seconds.toFixed(2)+' s · '+f+'/'+$('timeline').max
    const phase=motion.phases.find(p=>seconds<p.to_s) || motion.phases.at(-1)
    $('phase').textContent=labels[phase.name]||phase.name
    invalidate()
  }
  function play(value){
    playing=!!motion&&value
    $('play').textContent=playing?'Ⅱ':'▶'
    $('play').setAttribute('aria-label',playing?'Pausar':'Reproducir')
    previous=performance.now()
    invalidate()
  }
  $('play').onclick=()=>play(!playing)
  $('timeline').oninput=()=>{play(false);seek(+$('timeline').value/motion.fps)}
  for(const [id,dir] of [['prev',-1],['next',1]])$(id).onclick=()=>{
    play(false)
    seek((Math.round(seconds*motion.fps)+dir)/motion.fps)
  }
  document.addEventListener('visibilitychange',()=>{previous=performance.now()})
  $('process').addEventListener('close',()=>{previous=performance.now()})
  document.addEventListener('keydown',event=>{
    if(!motion||$('process').open||event.target.matches('button,input,select'))return
    const id={Space:'play',ArrowRight:'next',ArrowLeft:'prev'}[event.code]
    if(id){ event.preventDefault(); $(id).click() }
  })
  const rest=[]
  for(const m of models){
    m.mesh.traverse(n=>{if(n.isBone)rest.push([n,n.position.clone(),n.quaternion.clone()])})
    m.gear=new T.Group()
    m.root.add(m.gear)
  }
  async function show(data){
    if(requested===data)return
    requested=data
    play(false)
    motion=null
    bindings=[]
    $('player').hidden=true
    for(const [node,pos,q] of rest){node.position.copy(pos);node.quaternion.copy(q)}
    for(const m of models){m.gear.clear();m.root.children[1].visible=true}
    if(!data){angle(0);resize();return}
    const [clip,...equipment]=await Promise.all([
      load('animations/'+data.slug+'.glb'),
      ...data.props.map(p=>load('props/'+p.prop+'.glb'))
    ])
    if(data!==requested)return
    motion=data
    for(const m of models.filter(m=>!m.old)){
      data.props.forEach((spec,i)=>{
        const obj=equipment[i].scene.children[0].clone()
        obj.name=spec.node
        m.gear.add(obj)
      })
      m.root.children[1].visible=!equipment.length
      for(const track of clip.animations[0].tracks){
        const [name,key]=track.name.split('.')
        const obj=m.root.getObjectByName(name)
        if(!obj?.[key])throw Error('Pista sin destino '+track.name)
        bindings.push([obj[key],track.createInterpolant()])
      }
    }
    $('timeline').max=Math.round(data.duration_s*data.fps)
    $('player').hidden=false
    angle(data.camera.yaw_deg)
    resize()
    seek(0)
    play(true)
  }

  function render(){
    frame=0
    if(playing&&!$('process').open){
      const now=performance.now()
      const elapsed=(now-previous)/1000
      previous=now
      seek((seconds+elapsed*Number($('speed').value))%motion.duration_s)
    }else if(playing)invalidate()
    const pitch=controls.getPolarAngle()
    const yaw=controls.getAzimuthalAngle()
    const z=orbit.zoom
    const center=controls.target.y
    const x=controls.target.x*Math.cos(yaw)-controls.target.z*Math.sin(yaw)
    camera.position.set(x,center+6*Math.cos(pitch),6*Math.sin(pitch))
    camera.lookAt(x,center,0)
    camera.zoom=z
    camera.updateProjectionMatrix()
    const [,depth,,width]=dimensions[motion?.slug]||[0,0,0,1.308]
    for(const {root,sex} of models){
      root.rotation.y=-yaw
      root.position.set((both?(sex==='female'?-.5:.5)*width:0)+depth*Math.sin(yaw),0,-depth*Math.cos(yaw))
    }
    renderer.render(scene,camera)
  }
  function invalidate(){
    if(!frame) frame=requestAnimationFrame(render)
  }
  function resize(){
    const {clientWidth:w,clientHeight:h}=canvas
    if(!w||!h)return
    const aspect=w/h
    const [,,height,width]=dimensions[motion?.slug]||[0,0,2.05,1.33]
    const size=Math.max(height,(width*(both?2:1)+.08)/aspect)/2
    renderer.setSize(w,h,false)
    for(const cam of [camera,orbit]){
      Object.assign(cam,{left:-size*aspect,right:size*aspect,top:size,bottom:-size})
      cam.updateProjectionMatrix()
    }
    invalidate()
  }
  new ResizeObserver(resize).observe(canvas)
  controls.addEventListener('change',()=>{
    const yaw=controls.getAzimuthalAngle()
    for(const b of $('angles').children)b.classList.toggle('on',Math.cos(yaw-Number(b.value)*Math.PI/180)>.99999)
    invalidate()
  })
  function angle(degrees){
    const a=degrees*Math.PI/180
    const center=dimensions[motion?.slug]?.[0]??.855
    controls.target.set(0,center,0)
    const pitch=motion ? motion.camera.pitch_deg : 7
    orbit.position.set(6*Math.sin(a),center+6*Math.tan(pitch*Math.PI/180),6*Math.cos(a))
    orbit.zoom=1
    orbit.updateProjectionMatrix()
    controls.update()
    invalidate()
  }
  for(const b of $('angles').children)b.onclick=()=>angle(+b.value)
  $('reset').onclick=()=>angle(motion?.camera.yaw_deg||0)
  function zoom(factor){
    orbit.zoom=T.MathUtils.clamp(orbit.zoom*factor,.6,6)
    orbit.updateProjectionMatrix()
    invalidate()
  }
  $('plus').onclick=()=>zoom(1.22)
  $('minus').onclick=()=>zoom(1/1.22)
  $('capture').onclick=()=>{
    if(frame)cancelAnimationFrame(frame)
    render()
    const image=document.createElement('canvas')
    image.width=canvas.width
    image.height=canvas.height
    const ctx=image.getContext('2d')
    ctx.fillStyle='#272e39'
    ctx.fillRect(0,0,image.width,image.height)
    ctx.drawImage(canvas,0,0)
    const a=document.createElement('a')
    a.href=image.toDataURL()
    a.download='myos-'+location.hash.slice(1)+'.png'
    a.click()
  }
  const ray=new T.Raycaster()
  let down
  function hit(e){
    const rect=canvas.getBoundingClientRect()
    ray.setFromCamera({x:2*(e.clientX-rect.left)/rect.width-1,y:1-2*(e.clientY-rect.top)/rect.height},camera)
    return ray.intersectObjects(models.filter(m=>m.root.visible).flatMap(m=>m.parts),false)[0]?.object.material.name
  }
  canvas.addEventListener('pointerdown',e=>{down=[e.clientX,e.clientY]})
  canvas.addEventListener('pointerup',e=>{
    if(down && Math.hypot(e.clientX-down[0],e.clientY-down[1])<4){
      const key=hit(e)
      if(key)select(key)
    }
    down=null
  })
  canvas.addEventListener('pointermove',e=>{
    hover(e.buttons||e.pointerType==='touch'?null:hit(e))
  })
  canvas.addEventListener('pointerleave',()=>hover(null))
  angle(0)
  return function update({body,primary,secondary,side,clip}){
    show(clip).catch(err=>{
      $('error').hidden=false
      $('error').textContent='Error de animación · '+err.message
      console.error(err)
    })
    both=body==='both'
    for(const {sex,root,parts,skeleton,old} of models){
      root.visible=(both||body===sex)&&old===$('legacy').checked
      root.position.x=both?(sex==='female'?-.654:.654):0
      skeleton.visible=root.visible&&$('bones').checked
      for(const part of parts){
        const m=part.material
        const name=m.name.replace(/_[lr]$/,'')
        const match=m.name.endsWith(side)
        m.color.set(match&&primary.includes(name)?0xff653e:
          match&&secondary.includes(name)?0x37bfc4:0xd4d9df)
        m.wireframe=$('wire').checked
        const active=match&&(primary.includes(name)||secondary.includes(name))
        m.userData.outfit.value=$('outfit').checked&&!m.wireframe?(active ? .23 : 1):0
        if(m.transparent!==skeleton.visible)m.needsUpdate=true
        m.transparent=skeleton.visible
        m.opacity=skeleton.visible?.34:1
        m.depthWrite=!skeleton.visible
      }
    }
    resize()
  }
}
