/* No network, automatic launch, message content or external lookup. */
(()=>{"use strict";
const by=id=>document.getElementById(id),hex=s=>typeof s==="string"&&/^[a-f0-9]{64}$/.test(s);
function render(){
 const u=new URL(location.href),q=new URLSearchParams(u.hash.slice(1)),get=k=>q.get(k),a=get("a");
 const valid=u.pathname==="/message.html"&&!u.search&&!u.username&&!u.password&&get("v")==="1"&&["r","c","m"].every(k=>hex(get(k)))&&(a===null||hex(a))&&[...q].length===(a?5:4)&&["v","r","c","m","a"].every(k=>q.getAll(k).length<=1);
 by("valid").hidden=true;by("instructions").hidden=true;by("link").value="";by("open-app").removeAttribute("href");by("status").textContent="";by("copy").onclick=null;
 if(!valid){by("title").textContent="Некорректная ссылка";by("description").textContent="Проверьте адрес сообщения.";return;}
 const p=new URLSearchParams({v:"1",r:get("r"),c:get("c"),m:get("m"),...(a?{a}:{})});const canonical=new URL("/message.html","https://aquamarinemessenger.pw");canonical.hash=p.toString();const native=new URL("aqua://message");native.search=p.toString();by("link").value=canonical.href;by("open-app").href=native.href;by("valid").hidden=false;by("title").textContent="Сообщение Aquamarine";by("description").textContent="Откройте сообщение в приложении с подходящим аккаунтом.";
 by("open").onclick=()=>{by("instructions").hidden=false;by("copy").focus();};by("copy").onclick=async()=>{try{await navigator.clipboard.writeText(canonical.href);by("status").textContent="Ссылка скопирована.";}catch{by("link").focus();by("link").select();by("status").textContent="Скопируйте выделенную ссылку.";}};
}
render();window.addEventListener("hashchange",render);
})();
