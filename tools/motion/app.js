import { stage } from './stage.js'

const $=id=>document.getElementById(id)
const icons={
  search:'M16 16l5 5 M18 10a8 8 0 1 1-16 0 8 8 0 1 1 16 0',
  expand:'M9 4H4v5m11-5h5v5M4 15v5h5m6 0h5v-5',
  layers:'M2 7l10-5 10 5-10 5zM2 12l10 5 10-5M2 17l10 5 10-5',
  plus:'M5 12h14M12 5v14',minus:'M5 12h14',x:'M6 6l12 12M6 18L18 6',
  reset:'M3 11a9 9 0 1 1 2 7M3 4v7h7',
  camera:'M3 7h4l2-3h6l2 3h4v13H3zM16 13a4 4 0 1 1-8 0 4 4 0 1 1 8 0',
  clock:'M21 12a9 9 0 1 1-18 0 9 9 0 1 1 18 0M12 7v5l3 2',
  orbit:'M4 9a10 5 0 1 0 16 0M9 7l-5 2 2 5M15 10a3 3 0 1 1-6 0 3 3 0 1 1 6 0',
  skeleton:'M14 4a2 2 0 1 1-4 0 2 2 0 1 1 4 0M12 7v7m-9-4 9-2 9 2M7 22l5-8 5 8',
  mesh:'M12 2l9 5v10l-9 5-9-5V7zM3 7l9 5 9-5m-9 5v10M3 17l9-15 9 15z'
}
document.querySelectorAll('[data-i]').forEach(el=>{
  el.innerHTML='<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"><path d="'+icons[el.dataset.i]+'"/></svg>'
})
const muscles = {
  neck:'Cuello',trapezius:'Trapecios',front_deltoids:'Deltoides anteriores',lateral_deltoids:'Deltoides laterales',
  rear_deltoids:'Deltoides posteriores',chest:'Pectorales',biceps:'Bíceps',triceps:'Tríceps',forearms:'Antebrazos',
  abs:'Abdominales',obliques:'Oblicuos',upper_back:'Espalda alta',lower_back:'Espalda baja',glutes:'Glúteos',
  abductors:'Abductores',adductors:'Aductores',quadriceps:'Cuádriceps',hamstrings:'Isquiotibiales',
  calves:'Gemelos',soleus:'Sóleo'
}
const equipment={machine:'Máquina',other:'Otro equipo',kettlebell:'Pesa rusa',dumbbell:'Mancuernas',
  bench:'Banco',cable:'Polea',barbell:'Barra',bands:'Bandas',medicine_ball:'Balón medicinal',
  exercise_ball:'Pelota',ez_curl_bar:'Barra Z',pull_up_bar:'Barra de dominadas',pool:'Piscina'}
const pilot=['bodyweight-squat','seated-cable-rows','dumbbell-bench-press']
const normalize=text=>text.toLowerCase().normalize('NFD').replace(/[\u0300-\u036f]/g,'')
const gear=e=>e.equipment.map(key=>equipment[key]||key).join(' · ')||'Peso corporal'
const name=key=>muscles[key]||key
const options=Object.entries(muscles).sort((a,b)=>a[1].localeCompare(b[1],'es'))
for(const [key,value] of options)$('zone').add(new Option(value,key))

// Small bilateral map for the list, keyed to the same groups as the GLBs.
const silhouette=[
  ['neck trapezius','M16 9L10 12H16Z'],
  ['chest upper_back','M16 12H10L11 18H16Z'],
  ['abs lower_back','M16 18H12L13 24H16Z'],
  ['obliques','M10 17L12 24H13L12 17Z'],
  ['front_deltoids lateral_deltoids rear_deltoids','M10 12Q6 12 6 17L10 16Z'],
  ['biceps triceps','M6 17L4 23H7L10 16Z'],
  ['forearms','M4 23L2 31L5 30L7 23Z'],
  ['glutes','M16 24H12L10 29H16Z'],
  ['quadriceps hamstrings abductors adductors','M10 29L11 37H14L16 29Z'],
  ['calves soleus','M11 37L10 42L11 48H13L14 37Z']
]
function preview(e){
  const half=silhouette.map(([keys,d])=>{
    const color=e.primary.some(k=>keys.split(' ').includes(k))?'#ff805c':'#717985'
    return '<path d="'+d+'" fill="'+color+'"/>'
  }).join('')
  return '<svg viewBox="0 0 32 50" aria-hidden="true" stroke="#191c22" stroke-width=".42"><ellipse cx="16" cy="5" rx="3.6" ry="4.5" fill="#929aa6"/>'+half+'<g transform="translate(32 0) scale(-1 1)">'+half+'</g></svg>'
}

let clips={}, audit={}, all=[], current, filter='all', body='both', side='', draw=()=>{}
function switchTo(id,value){
  for(const button of $(id).children){
    button.classList.toggle('on',button.value===value)
    button.setAttribute('aria-pressed',button.value===value)
  }
}
function segment(id,fn){
  for(const button of $(id).children)button.onclick=()=>{
    switchTo(id,button.value)
    fn(button.value)
  }
}
function catalog(){
  const text=normalize($('query').value.trim())
  const visible=all.filter(e=>(filter==='all'||(filter==='start'&&e.starter)||(filter==='done'&&clips[e.slug]))&&e.search.includes(text))
  $('total').textContent=visible.length
  $('list').replaceChildren()
  if(!visible.length){
    const p=document.createElement('p')
    p.textContent='Sin resultados para esta búsqueda.'
    $('list').append(p)
  }
  const frag=document.createDocumentFragment()
  for(const e of visible){
    const b=document.createElement('button')
    b.value=e.slug
    b.innerHTML=preview(e)
    const row=document.createElement('div'), sub=document.createElement('small')
    row.textContent=e.name.es
    sub.textContent=(clips[e.slug]?'▶  ':'')+gear(e)+(e.starter?' · Inicio':'')
    row.append(sub)
    b.append(row)
    b.onclick=()=>{
      choose(e)
      if(matchMedia('(max-width:850px)').matches)document.querySelector('.studio').scrollIntoView()
    }
    frag.append(b)
  }
  $('list').append(frag)
  switchTo('list',current.slug)
  $('list').scrollTop=0
}
function update(){
  const zone=$('zone').value
  const primary=zone?[zone]:current.primary
  const secondary=zone?[]:current.secondary
  $('material').textContent=zone&&zone!=='clear'?zone+(side||'_{l,r}'):''
  const clip=$('legacy').checked||$('rest').checked?null:clips[current.slug]||null
  document.querySelector('.badge').textContent=clip?'30 fps':'Pose A'
  document.querySelector('.pending strong').textContent=clip?'Piloto · '+clip.duration_s+' s':clips[current.slug]?'En reposo':'Animación pendiente'
  $('status').textContent=clip?'Bucle en revisión. Abrí Proceso para ver las mediciones y los supuestos.':
    clips[current.slug]?'Desactivá la vista anterior y la pose A para reproducir.':'La ficha muestra las regiones musculares en reposo.'
  draw({body,primary,secondary,side,clip})
}
function focus(key='',suffix=''){
  $('zone').value=key
  side=suffix
  switchTo('sides',side)
  update()
}
function choose(e){
  current=e
  history.replaceState(null,'','#'+e.slug)
  switchTo('list',e.slug)
  $('title').textContent=e.name.es
  $('legacy').checked=false
  $('rest').checked=false
  const info=$('clipInfo')
  info.replaceChildren()
  const meta=clips[e.slug]
  if(meta){
    const title=document.createElement('h3')
    title.textContent=e.name.es+' · '+meta.duration_s+' s'
    info.append(title)
    for(const assumption of meta.assumptions){
      const p=document.createElement('p')
      p.textContent=assumption
      info.append(p)
    }
    for(const sex of ['female','male']){
      const r=audit[e.slug][sex]
      const p=document.createElement('p')
      const count=Object.values(r.intersections).reduce((n,item)=>n+item.frames,0)
      p.textContent=(sex==='female'?'Mujer':'Varón')+' · '+r.frames+' cuadros · '+count+' detecciones de cruce · Deslizamiento máx. '+Math.max(...Object.values(r.max_drift_mm))+' mm'
      info.append(p)
    }
    const links=document.createElement('div')
    links.className='links'
    for(const [label,url] of [['Movimiento','animations/'+e.slug+'.glb'],['Ficha','animations/'+e.slug+'.json'],['Informe','review/audit.json'],['Vistas','review/'+e.slug+'.png'],['Referencia',meta.sources[1]]]){
      const link=document.createElement('a')
      link.textContent=label
      link.href=url
      link.target='_blank'
      link.rel='noopener'
      links.append(link)
    }
    info.append(links)
  }
  $('groups').replaceChildren()
  for(const [set,label] of [['primary','Principales'],['secondary','Secundarios']]){
    if(!e[set].length)continue
    const group=document.createElement('div')
    group.className='group'
    const title=document.createElement('div')
    title.className='dot'+(set==='secondary'?' other':'')
    title.textContent=label
    group.append(title)
    for(const k of e[set]){
      const b=document.createElement('button')
      b.textContent=name(k)
      b.onclick=()=>focus($('zone').value===k?'':k)
      group.append(b)
    }
    $('groups').append(group)
  }
  $('equipment').textContent=gear(e)+(e.steps.es?.length?'':' · Pasos en inglés')
  $('steps').replaceChildren()
  for(const step of (e.steps.es?.length?e.steps.es:e.steps.en)||[]){
    const li=document.createElement('li')
    li.textContent=step
    $('steps').append(li)
  }
  focus()
}
function tabs(value){
  $('map').hidden=value!=='map'
  $('info').hidden=value!=='info'
}
function showPart(key){
  $('hint').hidden=!key
  if(key)$('hint').textContent=key==='body'?'Cuerpo':name(key.slice(0,-2))+(key.endsWith('_l')?' · Izq.':' · Der.')
}
function inspect(key){
  tabs('map')
  switchTo('tabs','map')
  if(key==='body'||key===$('zone').value+side)focus()
  else focus(key.slice(0,-2),key.slice(-2))
}
function stats(report){
  $('stats').innerHTML='<tr><th>Por modelo</th><th>Mujer</th><th>Varón</th></tr>'
  for(const [key,label] of Object.entries({triangles:'Triángulos',bones:'Huesos',materials:'Materiales',maxWeights:'Influencias máx.',bytes:'Bytes',errors:'Errores',warnings:'Advertencias'})){
    const row=$('stats').insertRow()
    for(const v of [label,report.female[key],report.male[key]])row.insertCell().textContent=v.toLocaleString('es-ES')
  }
}
async function init(){
  const data=await fetch('catalog.json').then(r=>r.json())
  const results=await Promise.all(pilot.map(slug=>fetch('animations/'+slug+'.json').then(r=>r.json())))
  clips=Object.fromEntries(results.map(r=>[r.slug,r]))
  audit=await fetch('review/audit.json').then(r=>r.json())
  const rank=e=>pilot.includes(e.slug)?pilot.indexOf(e.slug):e.starter?3:4
  all=data.sort((a,b)=>rank(a)-rank(b)||a.name.es.localeCompare(b.name.es,'es'))
  for(const e of all)e.search=normalize([e.name.es,e.name.en,e.slug,gear(e),...[...e.primary,...e.secondary].map(name)].join(' '))
  choose(all.find(e=>e.slug===location.hash.slice(1))||all[0])
  if(new URLSearchParams(location.search).has('modelos')){ $('rest').checked=true; focus('clear') }
  catalog()
  segment('filters',v=>{filter=v;catalog()})
  segment('bodies',v=>{body=v;update()})
  segment('sides',v=>{side=v;update()})
  segment('tabs',tabs)
  $('query').oninput=catalog
  $('zone').onchange=()=>focus($('zone').value)
  $('rest').onchange=$('legacy').onchange=$('outfit').onchange=$('wire').onchange=$('bones').onchange=update
  $('expand').onclick=()=>document.querySelector('.studio').classList.toggle('large')
  document.addEventListener('keydown',e=>{
    if(e.key==='Escape')document.querySelector('.studio').classList.remove('large')
  })
  $('making').onclick=()=>$('process').showModal()
  $('close').onclick=()=>$('process').close()
  stats(await fetch('models/validation.json').then(r=>r.json()))
  draw=await stage(inspect,showPart)
  update()
  $('error').hidden=true
}
init().catch(error=>{
  $('error').textContent='No se pudo abrir el visor. Revisá WebGL 2 y los archivos locales.'
  console.error(error)
})
