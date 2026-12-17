use std::fmt::Write as _;

use super::{
    clip::{finite_or, valid_selector, MAX_SCROLL},
    ClipStrategy, CssPoint, ScrollbarPolicy, WebClipSpec,
};

const OVERSCROLL: &str = "html{overscroll-behavior:none !important}";
const GUTTER: &str = "*::-webkit-scrollbar-thumb,*::-webkit-scrollbar-track,\
    *::-webkit-scrollbar-corner{background:transparent;border:0}\
    *::-webkit-scrollbar-button{display:none}";
const HIDE: &str = "html,body,*{scrollbar-width:none!important}\
    *::-webkit-scrollbar{display:none!important}";

pub fn build_injection(spec: &WebClipSpec, geometry_css_translate: CssPoint) -> String {
    let mut css = OVERSCROLL.to_owned();
    match spec.scrollbar {
        ScrollbarPolicy::TransparentGutter if spec.viewport.scrollbar_w_css > 0 => {
            let w = spec.viewport.scrollbar_w_css.min(40);
            let _ = write!(
                css,
                "html::-webkit-scrollbar,body::-webkit-scrollbar,*::-webkit-scrollbar\
                {{width:{w}px;height:{w}px;background:transparent}}{GUTTER}"
            );
        }
        ScrollbarPolicy::Hide => css.push_str(HIDE),
        ScrollbarPolicy::TransparentGutter | ScrollbarPolicy::Native => {}
    }
    for selector in spec
        .hide_selectors
        .iter()
        .take(16)
        .filter(|s| valid_selector(s))
    {
        css.push_str(selector.trim());
        css.push_str("{display:none!important}");
    }
    if spec.strategy == ClipStrategy::CssTransform {
        let x = finite_or(geometry_css_translate.x, 0.0);
        let y = finite_or(geometry_css_translate.y, 0.0);
        let w = spec.viewport.width_css;
        let h = spec.viewport.height_css;
        let _ = write!(
            css,
            "html{{transform:translate({x}px,{y}px)!important;\
            transform-origin:0 0!important;width:{w}px!important;height:{h}px!important;\
            overflow:hidden!important}}"
        );
    }

    let mut script = "(()=>{if(window!==window.top)return;const css=".to_owned();
    push_js_string(&mut script, &css);
    script.push_str(
        ";const install=()=>{const st=document.createElement('style');st.id='__pinlet';\
         st.textContent=css;(document.head||document.documentElement).appendChild(st)};\
         if(document.documentElement)install();else{const observer=new MutationObserver(()=>{\
         if(document.documentElement){observer.disconnect();install()}});\
         observer.observe(document,{childList:true})}",
    );
    let sx = finite_or(spec.scroll.x, 0.0).clamp(0.0, MAX_SCROLL);
    let sy = finite_or(spec.scroll.y, 0.0).clamp(0.0, MAX_SCROLL);
    if sx > 0.0 || sy > 0.0 {
        let _ = write!(script, ";const sx={sx},sy={sy};");
        script.push_str(
            "const cancel=new AbortController();\
             for(const type of ['wheel','keydown','pointerdown'])\
             addEventListener(type,()=>cancel.abort(),{capture:true,passive:true,signal:cancel.signal});\
             const restore=()=>{const end=performance.now()+3000;const tick=()=>{\
             if(cancel.signal.aborted)return;\
             if(performance.now()>end){cancel.abort();return}\
             const root=document.documentElement;\
             if(root.scrollWidth-innerWidth>=sx&&root.scrollHeight-innerHeight>=sy){\
             scrollTo({left:sx,top:sy,behavior:'instant'});cancel.abort()}else requestAnimationFrame(tick)};\
             requestAnimationFrame(tick)};\
             if(document.readyState==='loading')addEventListener('DOMContentLoaded',restore,{once:true,signal:cancel.signal});\
             else restore()",
        );
    }
    script.push_str("})();");
    script
}

fn push_js_string(out: &mut String, value: &str) {
    out.push('"');
    for unit in value.encode_utf16() {
        match unit {
            0x22 => out.push_str("\\\""),
            0x5c => out.push_str("\\\\"),
            0x20..=0x3b | 0x3d..=0x7e => out.push(char::from(unit as u8)),
            _ => {
                let _ = write!(out, "\\u{unit:04x}");
            }
        }
    }
    out.push('"');
}
