//! The web build's word breaker: the browser's own `Intl.Segmenter` with word granularity, whose
//! dictionary cuts Chinese, Japanese and Thai into words, so a double click on 公园 in
//! 我们一起去公园散步 selects 公园 and Alt+→ goes a word at a time. It adds nothing to the engine's
//! size. Other builds keep the document model's rule (a stretch of Chinese is one word; `docs/gaps.md`).

/// Sets the browser's word breaker for this thread (the editor's worker), once.
pub(crate) fn install() {
    #[cfg(target_arch = "wasm32")]
    if !kition_doc_engine::doc::words::has_word_breaker()
        && let Some(breaker) = web::Browser::new()
    {
        kition_doc_engine::doc::words::set_word_breaker(Some(std::rc::Rc::new(breaker)));
    }
}

#[cfg(target_arch = "wasm32")]
mod web {
    use js_sys::{Array, Intl, JsString, Object, Reflect};
    use kition_doc_engine::doc::words::WordBreaker;
    use kition_kit::wasm_bindgen::{JsCast, JsValue};

    /// `Intl.Segmenter('zh-CN', { granularity: 'word' })`.
    pub(super) struct Browser(Intl::Segmenter);

    impl Browser {
        pub(super) fn new() -> Option<Browser> {
            let intl = Reflect::get(&js_sys::global(), &JsValue::from_str("Intl")).ok()?;
            if !Reflect::has(&intl, &JsValue::from_str("Segmenter")).unwrap_or(false) {
                return None;
            }
            let options = Object::new();
            Reflect::set(&options, &JsValue::from_str("granularity"), &JsValue::from_str("word")).ok()?;
            let locales = Array::of1(&JsValue::from_str("zh-CN"));
            Some(Browser(Intl::Segmenter::new(&locales, &options)))
        }
    }

    impl WordBreaker for Browser {
        fn breaks(&self, run: &str) -> Vec<usize> {
            let segments = self.0.segment(run);
            let Ok(Some(iter)) = js_sys::try_iter(&segments) else { return Vec::new() };
            let mut out = Vec::new();
            let mut at = 0usize;
            for item in iter {
                let Ok(item) = item else { break };
                let Ok(piece) = Reflect::get(&item, &JsValue::from_str("segment")) else { break };
                let Some(piece) = piece.dyn_ref::<JsString>().map(String::from) else { break };
                at = at.saturating_add(piece.len());
                if at >= run.len() {
                    break;
                }
                out.push(at);
            }
            out
        }
    }
}
