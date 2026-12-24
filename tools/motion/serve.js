import { createServer } from 'node:http'
import { readFile, stat } from 'node:fs/promises'
import { homedir } from 'node:os'
import { join, extname } from 'node:path'
import { fileURLToPath } from 'node:url'

const root = fileURLToPath(new URL('.',import.meta.url))
const catalog = process.env.MYOS_CATALOG || join(homedir(),'.cache/myos-kit/animaciones/ejercicios.json')
const types = {'.html':'text/html', '.css':'text/css', '.js':'text/javascript', '.json':'application/json',
  '.png':'image/png','.glb':'model/gltf-binary','.svg':'image/svg+xml','.py':'text/plain'}
const routes = new Map([['/', 'index.html'],['/logo.svg','../../brand/svg/myos-wordmark-reversed.svg'],
  ['/favicon.svg','../../brand/svg/favicon.svg'],['/catalog.json',catalog]])
const files = ['review/v1/character_female.glb','review/v1/character_male.glb','style.css','app.js','stage.js','build.py','models/validation.json','models/myos.blend',
  'models/character_female.glb','models/character_male.glb','node_modules/three/build/three.module.js',
  'node_modules/three/build/three.core.js',...['loaders/GLTFLoader','controls/OrbitControls','utils/BufferGeometryUtils','utils/SkeletonUtils']
    .map(name=>'node_modules/three/examples/jsm/'+name+'.js')]
files.push('review/audit.json')
for(const slug of ['bodyweight-squat','dumbbell-bench-press','seated-cable-rows']){
  files.push('animations/'+slug+'.glb','animations/'+slug+'.json','review/'+slug+'.png')
}
for(const prop of ['bench','dumbbell','cable_station','v_handle'])files.push('props/'+prop+'.glb')
for (const file of files) routes.set('/'+file,file)
await stat(catalog)
createServer(async (req,res)=>{
  const file = routes.get(req.url.split('?')[0])
  try {
    if (!file || !['GET','HEAD'].includes(req.method)) throw Error()
    const bytes = await readFile(file===catalog?catalog:join(root,file))
    res.writeHead(200,{'Content-Type':types[extname(file)]||'application/octet-stream',
      'Content-Length':bytes.length,'Cache-Control':'no-cache','X-Content-Type-Options':'nosniff'})
    res.end(bytes)
  } catch {
    res.writeHead(404).end()
  }
}).listen(Number(process.env.PORT||4173),'127.0.0.1',function(){
  console.log('Myos · http://127.0.0.1:'+this.address().port)
})
