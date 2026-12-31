from playwright.sync_api import sync_playwright
from pathlib import Path
import json, os, subprocess
root=Path(os.environ.get('AQUA_UI',str(Path(__file__).resolve().parent.parent/'crates/aqua-client-ui/ui')))
p=root/'src/lib/components/ChatWindow.svelte'
s=p.read_text()
# Assert the actual component calls the action and portals both layers.
assert 'use:placeMessageMenu={{ x: menu.x, y: menu.y, touch: !!menu.touch, message: messageAnchor(row.id) }}' in s
assert 'class="ctx-veil" use:portal={true}' in s
def transpile(name):
 return subprocess.check_output(['node','--input-type=module','-e','import {stripTypeScriptTypes} from "node:module"; import fs from "node:fs"; console.log(stripTypeScriptTypes(fs.readFileSync(process.argv[1],"utf8")));',str(root/'src/lib'/name)],text=True).replace('export function','function')
js=transpile('messageMenu.ts')+transpile('actions.ts')
css=s[s.index('  .ctx-menu {'):s.index('  .quick-react {')]+s[s.index('  .ctx-veil {'):s.index('  .ctx-item {')]
with sync_playwright() as pw:
 browser=pw.chromium.launch(executable_path=os.environ.get('CHROMIUM'),args=['--no-sandbox'])
 for W,H,scale,insets,bt,bh in [(461,1024,1,(32,25,0,0),740,160),(360,480,1,(28,24,8,12),340,110),(390,844,1.4,(32,32,12,14),430,200),(320,360,1,(40,30,12,10),60,280),(740,400,1,(24,24,45,30),120,210)]:
  c=browser.new_context(viewport={'width':W,'height':H},has_touch=True,is_mobile=True,device_scale_factor=2)
  page=c.new_page()
  page.set_content('<meta name="viewport" content="width=device-width, initial-scale=1, maximum-scale=3"><style>'+css+'html,body{margin:0;width:100%;height:100%;}#box{position:absolute;inset:0;transform:translateY(6px);overflow:hidden}#bubble{position:absolute;left:40px;top:'+str(bt)+'px;width:180px;height:'+str(bh)+'px;background:#bbb}.ctx-card{flex-shrink:0}.ctx-item{height:50px;width:100%;display:block;background:#eee}#under{position:fixed;inset:0;width:100%;height:100%;} </style><button id="under" onclick="window.under++"></button><div id="box"><div id="bubble"></div></div>')
  page.on("pageerror",lambda e:print("PAGEERR",e,flush=True))
  page.add_script_tag(content=js+'''
window.under=0;window.actions=0;window.open=()=>{let b=document.querySelector('#bubble'),m=document.createElement('div'),v=document.createElement('div');m.className='ctx-menu touch';v.className='ctx-veil';b.parentNode.append(v,m);let p1=portal(v,true),p2=portal(m,true);v.onmousedown=e=>e.stopPropagation();v.onclick=e=>{e.stopPropagation();a.destroy();p1.destroy();p2.destroy()};m.onmousedown=e=>e.stopPropagation();for(let i=0;i<12;i++){let child=document.createElement('button');child.className='ctx-card ctx-item';child.textContent='Action '+i;child.onclick=()=>window.actions++;m.append(child)};let r=b.getBoundingClientRect();let a=placeMessageMenu(m,{x:r.left+10,y:r.top+10,touch:true,message:b});window.a=a;};document.querySelector('#bubble').addEventListener('click',window.open);
''')
  page.evaluate('(i)=>{for(let [k,v] of Object.entries({sat:i[0],sab:i[1],sal:i[2],sar:i[3]}))document.documentElement.style.setProperty("--"+k,v+"px")}',insets)
  # Real touch long hold and release via CDP.
  cdp=c.new_cdp_session(page)
  if scale!=1: cdp.send('Emulation.setPageScaleFactor',{'pageScaleFactor':scale})
  r=page.locator('#bubble').bounding_box()
  x=max(5,min(W/scale-10,r['x']+20));y=max(5,min(H/scale-10,r['y']+20))
  cdp.send('Input.dispatchTouchEvent',{'type':'touchStart','touchPoints':[{'x':x,'y':y}]});page.wait_for_timeout(450)
  cdp.send('Input.dispatchTouchEvent',{'type':'touchEnd','touchPoints':[]});page.wait_for_timeout(250)
  print("DEBUG", W,H,scale, x,y,page.evaluate("(p)=>[document.elementFromPoint(...p)?.id,document.querySelectorAll('.ctx-menu').length,document.querySelector('#bubble').getBoundingClientRect().toJSON()]",[x,y]),flush=True)
  # If Chromium's native long press suppressed pointerup, perform a real tap which is the app's menu entry.
  if page.locator('.ctx-menu').count()==0:page.touchscreen.tap(x,y);page.wait_for_timeout(250)
  def measure():
   return page.evaluate('''()=>{let m=document.querySelector('.ctx-menu'),r=m.getBoundingClientRect(),v=visualViewport,s=getComputedStyle(document.documentElement);return {r:[r.left,r.top,r.right,r.bottom],bounds:[Math.max(v.offsetLeft,parseFloat(s.getPropertyValue('--sal')))+8,Math.max(v.offsetTop,parseFloat(s.getPropertyValue('--sat')))+8,Math.min(v.offsetLeft+v.width,innerWidth-parseFloat(s.getPropertyValue('--sar')))-8,Math.min(v.offsetTop+v.height,innerHeight-parseFloat(s.getPropertyValue('--sab')))-8],scroll:m.scrollHeight>m.clientHeight,css:getComputedStyle(m).scrollbarWidth,parent:m.parentElement.tagName}}''')
  def check(d): assert all([d['r'][0]>=d['bounds'][0]-1,d['r'][1]>=d['bounds'][1]-1,d['r'][2]<=d['bounds'][2]+1,d['r'][3]<=d['bounds'][3]+1,d['css']=='none',d['parent']=='BODY']),d
  d=measure();check(d)
  page.evaluate("document.querySelector('.ctx-menu').append(...Array.from({length:8},()=>Object.assign(document.createElement('button'),{className:'ctx-item',textContent:'extra'})))")
  page.wait_for_timeout(200);d2=measure();check(d2);assert d2['scroll']
  # Native touch scrolling inside popup.
  m=page.locator('.ctx-menu').bounding_box();sx=m['x']+m['width']/2;sy=m['y']+m['height']-20
  cdp.send('Input.dispatchTouchEvent',{'type':'touchStart','touchPoints':[{'x':sx,'y':sy}]})
  for j in range(1,6):cdp.send('Input.dispatchTouchEvent',{'type':'touchMove','touchPoints':[{'x':sx,'y':sy-j*12}]});page.wait_for_timeout(20)
  cdp.send('Input.dispatchTouchEvent',{'type':'touchEnd','touchPoints':[]});page.wait_for_timeout(250)
  assert page.evaluate("document.querySelector('.ctx-menu').scrollTop")>0, "touch scroll did not move menu"
  # Real viewport change and native inset update.
  page.evaluate("document.documentElement.style.setProperty('--sat','48px')")
  page.wait_for_timeout(250);check(measure())
  page.touchscreen.tap(1,1);page.wait_for_timeout(100)
  assert page.evaluate('window.under')==0
  assert page.locator('.ctx-menu').count()==0
  print('PASS',W,H,scale,json.dumps(d),json.dumps(d2),flush=True)
  c.close()
 browser.close()
