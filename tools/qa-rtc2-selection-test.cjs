const path=require("path"),ui=path.join(__dirname,"../crates/aqua-client-ui/ui"),esbuild=require(path.join(ui,"node_modules/esbuild"));
const stubs={
 stores:'import {writable} from "svelte/store"; export const info=writable(null);',
 "CallModal.svelte":'import {writable} from "svelte/store"; export const callState=writable({kind:"idle"});',
 groupCall:'import {writable} from "svelte/store"; export const groupCall=writable(null);',
 privacy:'export const allowed=()=>true;',
 "Toast.svelte":'export const showToast=()=>{};',
 rtc2Android:'export const startAndroidRtc2=()=>()=>{};',
 i18n:'export const tr=x=>x;',
 core:'export const invoke=(c,a)=>globalThis.__mockInvoke(c,a);',
 event:'export const listen=()=>Promise.resolve(()=>{});'
};
esbuild.build({entryPoints:[path.join(ui,"tests/rtc2SelectionRace.test.ts")],bundle:true,platform:"node",format:"cjs",outfile:path.join(ui,"tests/.out/rtc2SelectionRace.test.cjs"),nodePaths:[path.join(ui,"node_modules")],plugins:[{name:"isolated-fixtures",setup(b){
 b.onResolve({filter:/(^|\/)(stores|CallModal\.svelte|groupCall|privacy|Toast\.svelte|rtc2Android|i18n)$/},a=>({path:a.path.split("/").at(-1),namespace:"fixture"}));
 b.onResolve({filter:/^@tauri-apps\/api\/(core|event)$/},a=>({path:a.path.split("/").at(-1),namespace:"fixture"}));
 b.onLoad({filter:/.*/,namespace:"fixture"},a=>({contents:stubs[a.path],loader:"js",resolveDir:ui}));
}}]}).then(()=>require(path.join(ui,"tests/.out/rtc2SelectionRace.test.cjs"))).catch(e=>{console.error(e);process.exit(1)});
