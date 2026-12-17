//! Local offline dark-theme centered search home HTML rendered via WebView2 `NavigateToString`
//! when `WidgetLauncherStyle::FullWorkspace` opens with no initial URL.

use pinlet_core::i18n::I18nStrings;

pub(super) fn render_html() -> String {
    render_for_strings(crate::system::locale::strings())
}

fn render_for_strings(s: &I18nStrings) -> String {
    let placeholder = escape_html(s.launcher_input_placeholder);
    format!(
        "<!doctype html><html><head><meta charset='utf-8'><style>{STYLE}</style></head>\
         <body><main class='stage'>\
         <div class='brand'>Pinlet</div>\
         <form id='f' class='search-box' autocomplete='off'>\
         <input id='q' type='text' autocomplete='off' spellcheck='false' \
         placeholder='{placeholder}' autofocus />\
         <button id='go' type='submit' aria-label='Go'>\
         <svg viewBox='0 0 24 24' width='20' height='20' fill='none' \
         stroke='currentColor' stroke-width='2.4' stroke-linecap='round' stroke-linejoin='round'>\
         <line x1='5' y1='12' x2='19' y2='12'></line>\
         <polyline points='13 6 19 12 13 18'></polyline>\
         </svg></button>\
         </form>\
         </main><script>{SCRIPT}</script></body></html>"
    )
}

fn escape_html(input: &str) -> String {
    input
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

const STYLE: &str = "\
*{box-sizing:border-box}\
html,body{margin:0;width:100%;height:100%;background:#18191C;color:#F2F3F5;\
font-family:'Segoe UI','Microsoft YaHei UI',system-ui,sans-serif;\
overflow:hidden;user-select:none;}\
body{display:flex;align-items:center;justify-content:center;}\
.stage{width:min(640px,88vw);display:flex;flex-direction:column;align-items:center;\
padding-bottom:9vh;}\
.brand{font-size:56px;font-weight:700;letter-spacing:-1.4px;color:#FFFFFF;\
margin-bottom:32px;line-height:1.05;\
text-shadow:0 6px 28px rgba(76,141,255,0.18);}\
.search-box{width:100%;height:56px;border-radius:9999px;background:#25272D;\
border:1px solid #3A3D47;box-shadow:0 12px 32px rgba(0,0,0,0.36);\
display:flex;align-items:center;padding:6px 7px 6px 24px;gap:12px;\
transition:border-color .16s ease,box-shadow .16s ease,background .16s ease;}\
.search-box:focus-within{background:#282A31;border-color:#4C8DFF;\
box-shadow:0 12px 36px rgba(76,141,255,0.22);}\
#q{flex:1;min-width:0;height:100%;border:none;outline:none;background:transparent;\
color:#F3F4F6;font-size:16px;font-family:inherit;caret-color:#4C8DFF;user-select:text;}\
#q::placeholder{color:#8E95A3;}\
#go{flex:0 0 42px;width:42px;height:42px;border-radius:9999px;border:none;\
background:#4C8DFF;color:#FFFFFF;display:flex;align-items:center;justify-content:center;\
cursor:pointer;transition:background .15s ease,transform .1s ease;}\
#go:hover{background:#3A7DF5;}\
#go:active{transform:scale(0.94);}";

const SCRIPT: &str = "\
(function(){\
var f=document.getElementById('f');\
var q=document.getElementById('q');\
function notify(payload){\
if(window.chrome&&window.chrome.webview){\
window.chrome.webview.postMessage(JSON.stringify(payload));\
}\
}\
function focusInput(){try{q.focus();}catch(_){}}\
f.addEventListener('submit',function(e){\
e.preventDefault();\
var v=(q.value||'').trim();\
if(!v){focusInput();return;}\
notify({type:'submit',query:v});\
});\
if(document.readyState==='loading'){\
document.addEventListener('DOMContentLoaded',function(){focusInput();notify({type:'ready'});});\
}else{\
focusInput();\
notify({type:'ready'});\
}\
setTimeout(focusInput,40);\
})();";

#[cfg(test)]
mod tests {
    use pinlet_core::i18n::AppLanguage;

    use super::*;

    #[test]
    fn start_page_renders_pinlet_brand_capsule_input_and_localized_placeholder() {
        let zh = render_for_strings(AppLanguage::ZhCn.resolve(None).strings());
        assert!(zh.contains("<div class='brand'>Pinlet</div>"));
        assert!(zh.contains("请输入网址或搜索内容..."));
        assert!(zh.contains("id='go'"));
        assert!(zh.contains("postMessage"));

        let tw = render_for_strings(AppLanguage::ZhTw.resolve(None).strings());
        assert!(tw.contains("請輸入網址或搜尋內容..."));

        let en = render_for_strings(AppLanguage::EnUs.resolve(None).strings());
        assert!(en.contains("Enter URL or search..."));
    }
}
