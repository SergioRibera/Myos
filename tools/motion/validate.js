import assert from 'node:assert/strict'
import { readFile, writeFile } from 'node:fs/promises'
import { validateBytes } from 'gltf-validator'

const muscles = ('neck trapezius front_deltoids lateral_deltoids rear_deltoids chest biceps triceps forearms ' +
  'abs obliques upper_back lower_back glutes abductors adductors quadriceps hamstrings calves soleus').split(' ')
const paired = keys => keys.flatMap(key => [key+'_l',key+'_r'])
const bones = ['hips','spine','chest','neck','head',...paired(
  'shoulder upper_arm lower_arm hand thumb index middle ring pinky upper_leg lower_leg foot toes'.split(' '))]
const report = {}
let reference
for (const sex of ['female','male']) {
  const data = await readFile(`models/character_${sex}.glb`)
  const { issues } = await validateBytes(data)
  assert.equal(issues.numErrors + issues.numWarnings, 0,JSON.stringify(issues.messages.slice(0,4)))
  const end = 20 + data.readUInt32LE(12)
  const gltf = JSON.parse(data.toString('utf8',20,end))
  const {nodes,skins,meshes,materials,accessors,bufferViews} = gltf
  assert.equal(skins.length,1)
  assert.equal(meshes.length,1)
  assert.ok(!gltf.animations && !gltf.textures)
  assert.deepEqual(materials.map(m=>m.name).sort(),['body',...paired(muscles)].sort())
  const skin = skins[0]
  const joints = skin.joints.map(i=>nodes[i])
  assert.deepEqual(joints.map(j=>j.name).sort(),[...bones].sort())
  const bind = accessors[skin.inverseBindMatrices]
  const view = bufferViews[bind.bufferView]
  const start = end + 8 + (view.byteOffset ?? 0) + (bind.byteOffset ?? 0)
  const skeleton = { joints, matrices:data.subarray(start,start+bind.count*64) }
  if (reference) assert.deepEqual(skeleton,reference)
  reference = skeleton
  const primitives = meshes[0].primitives
  assert.equal(new Set(primitives.map(p=>p.material)).size,41)
  let triangles=0, maxWeights=0, minY=Infinity, maxY=-Infinity
  for (const p of primitives) {
    triangles += accessors[p.indices].count/3
    const attr = p.attributes
    assert.ok('JOINTS_0' in attr && !('WEIGHTS_1' in attr))
    const pos = accessors[attr.POSITION]
    minY = Math.min(minY,pos.min[1])
    maxY = Math.max(maxY,pos.max[1])
    const weights = accessors[attr.WEIGHTS_0]
    assert.equal(weights.componentType,5126)
    const wv = bufferViews[weights.bufferView]
    for(let i=0;i<weights.count;i++){
      const offset = end+8+(wv.byteOffset??0)+(weights.byteOffset??0)+i*(wv.byteStride??16)
      const w = [0,4,8,12].map(k=>data.readFloatLE(offset+k))
      assert.ok(Math.abs(w.reduce((a,b)=>a+b)-1)<1e-5)
      maxWeights=Math.max(maxWeights,w.filter(x=>x>0).length)
    }
  }
  assert.ok(triangles <= 20000 && Math.abs(minY)<1e-6 && maxY>1.7 && maxY<1.8)
  report[sex]={triangles, maxWeights, height:maxY, bones:joints.length, materials:materials.length,
    bytes:data.length, errors:issues.numErrors, warnings:issues.numWarnings}
}
console.table(report)
await writeFile('models/validation.json',JSON.stringify(report,null,2)+'\n')

// Check the actual motion-only binaries against the accepted shared skeleton.
const results=JSON.parse(await readFile('review/audit.json'))
const gear=new Set()
for(const slug of ['bodyweight-squat','seated-cable-rows','dumbbell-bench-press']){
  const info=JSON.parse(await readFile('animations/'+slug+'.json'))
  const bytes=await readFile('animations/'+slug+'.glb')
  const {issues}=await validateBytes(bytes)
  assert.equal(issues.numErrors+issues.numWarnings,0)
  const doc=JSON.parse(bytes.toString('utf8',20,20+bytes.readUInt32LE(12)))
  assert.equal(doc.animations.length,1)
  for(const key of ['meshes','materials','textures','skins','images'])assert.ok(!(key in doc))
  for(const node of reference.joints)assert.deepEqual(doc.nodes.find(n=>n.name===node.name),node)
  const targets=new Set()
  for(const {target} of doc.animations[0].channels){
    const name=doc.nodes[target.node].name
    assert.ok(target.path==='rotation'||(target.path==='translation'&&(name==='hips'||name.startsWith('prop_'))))
    targets.add(name+'.'+target.path)
  }
  for(const name of bones)assert.ok(targets.has(name+'.rotation'))
  assert.ok(targets.has('hips.translation'))
  assert.equal(info.slug,slug)
  assert.equal(info.fps,30)
  assert.ok(info.loop)
  for(const item of info.props){
    assert.ok(doc.nodes.some(n=>n.name===item.node))
    if(item.held_by.length){
      assert.ok(targets.has(item.node+'.translation'))
      assert.ok(targets.has(item.node+'.rotation'))
    }
    gear.add(item.prop)
  }
  for(const sex of ['female','male']){
    const check=results[slug][sex]
    assert.equal(check.frames,Math.round(info.duration_s*info.fps)+1)
    assert.ok(check.loop)
    assert.deepEqual(check.outside_limits,[])
    for(const {frames} of Object.values(check.intersections))assert.equal(frames,0)
    for(const drift of Object.values(check.max_drift_mm))assert.ok(drift<1)
    for(const [part,[lo,hi]] of Object.entries(check.gaps_mm)){
      assert.ok(lo>=-.01)
      if(part!=='floor')assert.ok(hi<1)
    }
  }
  console.log(slug,bytes.length,'bytes')
}
for(const prop of gear){
  const {issues}=await validateBytes(await readFile('props/'+prop+'.glb'))
  assert.equal(issues.numErrors+issues.numWarnings,0)
}
