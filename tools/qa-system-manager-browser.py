from playwright.sync_api import sync_playwright
import re,os,threading,http.server,functools
from pathlib import Path
root=Path(__file__).resolve().parent.parent
port=int(os.environ.get("AQUA_TEST_PORT","5199"))
server=http.server.ThreadingHTTPServer(("127.0.0.1",port),functools.partial(http.server.SimpleHTTPRequestHandler,directory=str(root/"crates/aqua-client-ui/ui/dist")))
threading.Thread(target=server.serve_forever,daemon=True).start()
src=(root/'tools/ui-shots.js').read_text()
mock=src.split('const mock = (card) => `',1)[1].split('`;\n',1)[0].replace('${card}','#F2EEE6')
mock=mock.replace('if (cmd === "init_app") return {','if (cmd === "init_app") return { data_dir:"/fixture/alpha",')
mock=mock.replace('if (cmd === "list_bots")', '''if (cmd === "bot_manager_list") return [{username:"shopbot",display_name:"Shop",hint:"0000",token_available:true}];
    if (cmd === "bot_manager_token") return "aqbot_synthetic";
    if (cmd === "list_sticker_pack_summaries") return [{id:"pack:test",title:"Test stickers",kind:"sticker",editable:true,source:null,item_count:2}];
    if (cmd === "list_owned_sticker_packs") return [];
    if (cmd === "applock_state") return {has:false,locked:false,salt:"",kind:"pin",auto_min:0,bio:false,wait_ms:0};
    if (cmd === "list_bots")''')
mock+='\nlocalStorage.setItem("aqua.lang","en"); localStorage.setItem("aqua.lock.v1",JSON.stringify({skipped:true,hash:"",salt:"",autoMin:0})); window.__shotChat=true; window.__TAURI_EVENT_PLUGIN_INTERNALS__={unregisterListener(){}};'
def settle(p,t=350): p.wait_for_timeout(t)
def previous(p):
    assert p.evaluate('window.__aquaBack(1)')
    settle(p)
def swipe(p,x,y,dx):
    c=p.context.new_cdp_session(p)
    c.send('Input.dispatchTouchEvent',{'type':'touchStart','touchPoints':[{'x':x,'y':y}]})
    for d in range(1,8):
        c.send('Input.dispatchTouchEvent',{'type':'touchMove','touchPoints':[{'x':x+dx*d/7,'y':y}]})
        p.wait_for_timeout(22)
    c.send('Input.dispatchTouchEvent',{'type':'touchEnd','touchPoints':[]})
    settle(p,450)
with sync_playwright() as pw:
    b=pw.chromium.launch(executable_path=os.environ.get('CHROMIUM'),headless=True,args=['--no-sandbox','--disable-dev-shm-usage'])
    for w,h in [(390,844),(320,480),(1280,800)]:
        mobile=w<721
        p=b.new_page(viewport={'width':w,'height':h},has_touch=mobile,is_mobile=mobile,device_scale_factor=1,user_agent='Mozilla/5.0 (Linux; Android 14; Pixel 8) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/130.0 Mobile Safari/537.36' if mobile else 'Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/130.0 Safari/537.36')
        errors=[]
        p.on('pageerror',lambda err:errors.append(str(err)))
        p.add_init_script(mock)
        p.goto(f'http://127.0.0.1:{port}/')
        settle(p,1800)
        for _ in range(2):
            l=p.get_by_text(re.compile(r'^(Not now|Не сейчас)$')).first
            if l.count() and l.is_visible():l.click(timeout=1600);settle(p)
        bot=p.get_by_test_id('bot-manager-entry')
        sticker=p.get_by_test_id('sticker-manager-entry')
        bot.wait_for(state='visible',timeout=7000)
        sticker.wait_for(state='visible')
        assert p.locator('.chat-item').filter(has_text='Bocchi').first.bounding_box()['y']<bot.bounding_box()['y'], 'normal system manager above regular chat'
        # Manager opens in the chat pane, not top-layer dialog.
        bot.click()
        page=p.locator('.main-pane section.manager')
        page.wait_for(state='visible')
        p.get_by_text('Shop',exact=True).first.wait_for()
        assert not p.locator('dialog[open]').count()
        r=page.bounding_box()
        assert r['y']>=0 and r['y']+r['height']<=h+1 and r['width']<=w+1,(r,w,h)
        assert p.evaluate('window.__cmds.filter(c=>c==="bot_manager_list").length')==1
        p.get_by_text('Shop',exact=True).first.click()
        p.get_by_text('Reset token',exact=True).wait_for()
        p.get_by_text('Reset token',exact=True).click()
        p.locator('[role=alertdialog]').wait_for()
        previous(p)
        assert not p.locator('.confirm-veil').count()
        previous(p)
        p.get_by_text('Your bots',exact=True).wait_for()
        if mobile:
            swipe(p,50,120,185)
        else:previous(p)
        page.wait_for(state='detached')
        # Sticker catalogue is summarized once, not the entire GIF library.
        before=p.evaluate('window.__cmds.filter(c=>c==="list_local_media").length')
        sticker.click()
        page.wait_for()
        p.get_by_text('Test stickers',exact=True).wait_for()
        assert p.evaluate('window.__cmds.filter(c=>c==="list_sticker_pack_summaries").length')==1
        assert p.evaluate('window.__cmds.filter(c=>c==="list_local_media").length')==before
        if mobile: swipe(p,50,120,185)
        else:previous(p)
        page.wait_for(state='detached')
        # Hide via row context options, persist across reload, reopen via search.
        row=bot.locator('..')
        row.get_by_role('button',name='More',exact=True).click()
        p.get_by_role('menuitem',name='Hide from chat list').click()
        assert not bot.count()
        p.reload();settle(p,1600)
        assert not bot.count()
        p.locator('#search').fill('Bot Manager')
        bot.wait_for(state='visible')
        bot.locator('..').get_by_role('button',name='More',exact=True).click()
        p.get_by_role('menuitem',name='Show in chat list').click()
        p.locator('#search').fill('')
        p.locator('#search').blur()
        settle(p)
        bot.wait_for(state='visible')
        bot.locator('..').get_by_role('button',name='More',exact=True).click()
        p.get_by_role('menuitem',name='Pin to top').click()
        assert bot.bounding_box()['y']<p.locator('.chat-item').filter(has_text='Bocchi').first.bounding_box()['y']
        bot.locator('..').get_by_role('button',name='More',exact=True).click()
        p.get_by_role('menuitem',name='Unpin').click()
        assert bot.bounding_box()['y']>p.locator('.chat-item').filter(has_text='Bocchi').first.bounding_box()['y']
        assert not errors,errors
        print(f'PASS {w}x{h}: main pane, nested Back, {"touch swipe" if mobile else "desktop Back"}, one summary load, hide/reload/search restore, pin/unpin; errors={errors[:3]}',flush=True)
        p.close()
    b.close()
