//! Conversation scripts checked on the existing GTK test thread.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

use gtk::prelude::*;

use super::{LINK_MENU_SCRIPT, MENU_SCRIPT, PATCH_SCRIPT, WebView};

async fn evaluate(page: &WebView, script: &str) -> String {
    let answer = Rc::new(RefCell::new(None));
    let received = Rc::clone(&answer);
    page.eval(script, move |value| *received.borrow_mut() = Some(value));
    for _ in 0..200 {
        if let Some(value) = answer.borrow_mut().take() {
            return value.expect("the conversation script runs");
        }
        gtk::glib::timeout_future(Duration::from_millis(50)).await;
    }
    panic!("the conversation script did not finish");
}

pub(crate) async fn metadata_preserves_disclosures() {
    let history = r#"<details class="trimmed"><summary>Show trimmed content</summary>
<div style="height:1600px">Quoted history</div></details>"#;
    for body in [
        format!("<div class=\"body text\">{history}</div>"),
        format!(
            "<div class=\"body html\"><template shadowrootmode=\"open\">{history}</template></div>"
        ),
    ] {
        check_body(&body).await;
    }
}

async fn check_body(body: &str) {
    let page = WebView::reading("mailrs-patch-check", |request| request.refuse());
    let loaded = Rc::new(Cell::new(false));
    let ready = Rc::clone(&loaded);
    page.on_loaded(move || ready.set(true));
    let window = gtk::Window::builder()
        .default_width(500)
        .default_height(300)
        .child(&page.widget())
        .build();
    window.present();
    let article = format!(
        r#"<article id="m-read" class="message expanded unread">
<details><summary>Details</summary><p>Sender and recipients</p></details>
{body}</article>"#
    );
    page.load_html(&format!(
        "<!doctype html><html><body>{article}</body></html>"
    ));
    for _ in 0..200 {
        if loaded.get() {
            break;
        }
        gtk::glib::timeout_future(Duration::from_millis(50)).await;
    }
    assert!(loaded.get(), "the disclosure fixture loads");
    assert_eq!(
        evaluate(
            &page,
            "var message = document.getElementById('m-read'); \
            message.querySelector('details').open = true; \
            (message.querySelector('.body').shadowRoot || message.querySelector('.body')).querySelector('details').open = true; \
            window.scrollTo(0, 500); window.beforeScroll = window.scrollY; \
            String(window.beforeScroll > 0)"
        )
        .await,
        "true",
        "the reader scrolls into expanded quoted history"
    );
    let read = article.replace(" expanded unread", " expanded");
    let patches = serde_json::to_string(&[("read", read)]).unwrap();
    let script = [PATCH_SCRIPT[0], &patches, PATCH_SCRIPT[1]].concat();
    assert_eq!(evaluate(&page, &script).await, "done");
    let state = evaluate(
        &page,
        "var message = document.getElementById('m-read'); \
        JSON.stringify([message.classList.contains('unread'), \
        message.querySelector('details').open, \
        (message.querySelector('.body').shadowRoot || message.querySelector('.body')).querySelector('details').open, \
        window.scrollY, window.beforeScroll])",
    )
    .await;
    let (unread, details, history, scroll, before): (bool, bool, bool, f64, f64) =
        serde_json::from_str(&state).unwrap();
    assert!(!unread, "the unread mark clears");
    assert!(details, "marking read keeps sender details open");
    assert!(history, "marking read keeps quoted history open");
    assert!(
        (scroll - before).abs() < 1.0,
        "the reading position stays: {before} -> {scroll}"
    );
    evaluate(&page, "var message = document.getElementById('m-read'); \
        message.querySelector('details').open = false; \
        (message.querySelector('.body').shadowRoot || message.querySelector('.body')).querySelector('details').open = false").await;
    let patches = serde_json::to_string(&[("read", article)]).unwrap();
    let script = [PATCH_SCRIPT[0], &patches, PATCH_SCRIPT[1]].concat();
    assert_eq!(evaluate(&page, &script).await, "done");
    let closed = evaluate(&page, "var message = document.getElementById('m-read'); \
        JSON.stringify([message.classList.contains('unread'), \
        message.querySelector('details').open, \
        (message.querySelector('.body').shadowRoot || message.querySelector('.body')).querySelector('details').open])").await;
    let state: (bool, bool, bool) = serde_json::from_str(&closed).unwrap();
    window.close();
    assert_eq!(
        state,
        (true, false, false),
        "refresh keeps disclosures closed"
    );
}

/// The menu button on each message asks for that message's menu through
/// the same `mailrs:menu/` link a right click uses.
pub(crate) async fn menu_button_asks_for_the_menu() {
    let page = WebView::reading("mailrs-menu-check", |request| request.refuse());
    page.add_script(MENU_SCRIPT);
    let asked = Rc::new(RefCell::new(Vec::<String>::new()));
    let seen = Rc::clone(&asked);
    page.on_navigate(move |uri| seen.borrow_mut().push(uri.to_string()));
    let loaded = Rc::new(Cell::new(false));
    let ready = Rc::clone(&loaded);
    page.on_loaded(move || ready.set(true));
    let window = gtk::Window::builder()
        .default_width(500)
        .default_height(300)
        .child(&page.widget())
        .build();
    window.present();
    page.load_html(
        "<!doctype html><html><body>\
         <article class=\"message collapsed\" id=\"m-old\"><button class=\"menu\" type=\"button\">x</button></article>\
         <article class=\"message expanded\" id=\"m-new\"><button class=\"menu\" type=\"button\">x</button></article>\
         </body></html>",
    );
    for _ in 0..200 {
        if loaded.get() {
            break;
        }
        gtk::glib::timeout_future(Duration::from_millis(50)).await;
    }
    assert!(loaded.get(), "the menu button fixture loads");
    evaluate(
        &page,
        "document.querySelector('#m-old .menu').click(); 'ok'",
    )
    .await;
    for _ in 0..100 {
        if !asked.borrow().is_empty() {
            break;
        }
        gtk::glib::timeout_future(Duration::from_millis(50)).await;
    }
    window.close();
    let asked = asked.borrow();
    assert!(
        asked.iter().any(|uri| uri.starts_with("mailrs:menu/old/")),
        "the older message's button asks for its menu: {asked:?}"
    );
}

async fn wait_until(cond: impl Fn() -> bool) {
    for _ in 0..100 {
        if cond() {
            return;
        }
        gtk::glib::timeout_future(Duration::from_millis(20)).await;
    }
}

pub(crate) async fn body_links_ask_for_the_link_menu() {
    #[derive(Debug, serde::Deserialize)]
    struct LinkPayload {
        load: String,
        href: String,
        #[serde(rename = "messageId")]
        message_id: Option<String>,
        x: f64,
        y: f64,
    }

    let page = WebView::reading("mailrs-link-menu-check", |request| request.refuse());
    page.add_script(LINK_MENU_SCRIPT);
    page.add_script(MENU_SCRIPT);
    let menu_asked = Rc::new(RefCell::new(Vec::<String>::new()));
    let seen_menu = Rc::clone(&menu_asked);
    page.on_navigate(move |uri| seen_menu.borrow_mut().push(uri.to_string()));
    let link_asked = Rc::new(RefCell::new(Vec::<LinkPayload>::new()));
    let seen_link = Rc::clone(&link_asked);
    page.on_message("mailrsLinkMenu", move |value| {
        let payload: LinkPayload = serde_json::from_str(value).expect("valid link menu JSON");
        seen_link.borrow_mut().push(payload);
    });
    let loaded = Rc::new(Cell::new(false));
    let ready = Rc::clone(&loaded);
    page.on_loaded(move || ready.set(true));
    let window = gtk::Window::builder()
        .default_width(500)
        .default_height(300)
        .child(&page.widget())
        .build();
    window.present();
    page.load_html(
        r##"<!doctype html><html data-load="7"><body>
        <article class="message expanded" id="m-one">
          <div class="header"><a id="sender" href="mailrs:contact/a@example.com">Alice</a></div>
          <div class="body html"><template shadowrootmode="open">
            <p id="plain">Hello</p>
            <a id="tracked" href="https://example.com/news?id=1&amp;utm_source=mail"><span class="body">Read</span></a>
            <a id="anchor" href="#section">Section</a>
          </template></div>
        </article>
        <article class="message expanded" id="m-two">
          <div class="body text">
            <a id="textlink" href="https://example.org/plain">Plain</a>
            <a id="maillink" href="mailto:dana+news@example.com?subject=Hi">Dana</a>
          </div>
        </article>
        <article class="message collapsed" id="m-folded">
          <div class="body text"><a id="foldedlink" href="https://example.org/folded">Folded</a></div>
        </article>
        </body></html>"##,
    );
    for _ in 0..200 {
        if loaded.get() {
            break;
        }
        gtk::glib::timeout_future(Duration::from_millis(50)).await;
    }
    assert!(loaded.get(), "the link menu fixture loads");

    evaluate(
        &page,
        "document.querySelector('#m-one .body').shadowRoot.querySelector('#tracked span')\
         .dispatchEvent(new MouseEvent('contextmenu',{bubbles:true,cancelable:true,composed:true,clientX:24,clientY:30})); 'ok'",
    )
    .await;
    wait_until(|| !link_asked.borrow().is_empty()).await;
    assert_eq!(link_asked.borrow().len(), 1, "shadow link asks once");
    {
        let got = &link_asked.borrow()[0];
        assert_eq!(got.load, "7");
        assert_eq!(got.href, "https://example.com/news?id=1&utm_source=mail");
        assert_eq!(got.message_id.as_deref(), Some("one"));
        assert_eq!((got.x, got.y), (24.0, 30.0));
    }
    assert!(
        menu_asked.borrow().is_empty(),
        "shadow link does not open the message menu: {:?}",
        menu_asked.borrow()
    );

    for (selector, expected_href, expected_len) in [
        ("#textlink", "https://example.org/plain", 2),
        ("#maillink", "mailto:dana+news@example.com?subject=Hi", 3),
    ] {
        evaluate(
            &page,
            &format!(
                "document.querySelector('{selector}')\
                 .dispatchEvent(new MouseEvent('contextmenu',{{bubbles:true,cancelable:true,composed:true,clientX:12,clientY:40}})); 'ok'"
            ),
        )
        .await;
        wait_until(|| link_asked.borrow().len() >= expected_len).await;
        assert_eq!(link_asked.borrow().len(), expected_len);
        let got = &link_asked.borrow()[expected_len - 1];
        assert_eq!(got.href, expected_href);
        assert_eq!(got.message_id.as_deref(), Some("two"));
    }

    for (focus_js, expected_href, expected_msg, expected_len) in [
        (
            "document.querySelector('#m-one .body').shadowRoot.querySelector('#tracked').focus()",
            "https://example.com/news?id=1&utm_source=mail",
            "one",
            4,
        ),
        (
            "document.querySelector('#textlink').focus()",
            "https://example.org/plain",
            "two",
            5,
        ),
    ] {
        evaluate(&page, &format!("{focus_js}; window.mailrsMenuKey(); 'ok'")).await;
        wait_until(|| link_asked.borrow().len() >= expected_len).await;
        assert_eq!(link_asked.borrow().len(), expected_len);
        let got = &link_asked.borrow()[expected_len - 1];
        assert_eq!(got.href, expected_href);
        assert_eq!(got.message_id.as_deref(), Some(expected_msg));
    }

    let fallbacks = [
        "document.querySelector('#m-one .body').shadowRoot.querySelector('#plain')",
        "document.querySelector('#m-one .body').shadowRoot.querySelector('#anchor')",
        "document.querySelector('#sender')",
    ];
    for (idx, target_js) in fallbacks.iter().enumerate() {
        let expected = idx + 1;
        evaluate(
            &page,
            &format!(
                "{target_js}.dispatchEvent(new MouseEvent('contextmenu',{{bubbles:true,cancelable:true,composed:true,clientX:10,clientY:10}})); 'ok'"
            ),
        )
        .await;
        wait_until(|| menu_asked.borrow().len() >= expected).await;
        assert_eq!(
            menu_asked.borrow().len(),
            expected,
            "fallback #{expected} asks for message menu once: {:?}",
            menu_asked.borrow()
        );
    }

    for (focus_js, expected_prefix, expected_total) in [
        (
            "document.querySelector('#sender').focus()",
            "mailrs:menu/one/",
            fallbacks.len() + 1,
        ),
        (
            "document.querySelector('#foldedlink').focus()",
            "mailrs:menu/folded/",
            fallbacks.len() + 2,
        ),
    ] {
        evaluate(&page, &format!("{focus_js}; window.mailrsMenuKey(); 'ok'")).await;
        wait_until(|| menu_asked.borrow().len() >= expected_total).await;
        assert_eq!(menu_asked.borrow().len(), expected_total);
        assert!(
            menu_asked.borrow()[expected_total - 1].starts_with(expected_prefix),
            "expected {expected_prefix}, got {:?}",
            menu_asked.borrow()[expected_total - 1]
        );
    }

    let before_links = link_asked.borrow().len();
    let before_menus = menu_asked.borrow().len();
    let had_selection = evaluate(
        &page,
        "var span = document.querySelector('#m-one .body').shadowRoot.querySelector('#tracked span');\
         var sel = window.getSelection(); sel.removeAllRanges();\
         sel.setBaseAndExtent(span.firstChild, 0, span.firstChild, span.firstChild.length);\
         span.dispatchEvent(new MouseEvent('mousedown',{bubbles:true,cancelable:true,composed:true,button:2,clientX:24,clientY:30}));\
         var active = String(window.mailrsHasSelection([span, span.parentNode, span.getRootNode()]));\
         span.dispatchEvent(new MouseEvent('mousedown',{bubbles:true,cancelable:true,composed:true,button:2,clientX:24,clientY:30}));\
         span.dispatchEvent(new MouseEvent('contextmenu',{bubbles:true,cancelable:true,composed:true,clientX:24,clientY:30}));\
         sel.removeAllRanges(); active",
    )
    .await;
    assert_eq!(had_selection, "true", "shadow-root selection is detected");
    gtk::glib::timeout_future(Duration::from_millis(100)).await;
    assert_eq!(
        link_asked.borrow().len(),
        before_links,
        "selected text in a shadow link does not open the link menu"
    );
    assert_eq!(
        menu_asked.borrow().len(),
        before_menus,
        "selected text in a shadow link does not open the message menu"
    );

    // WebKit on macOS selects the word or link under the pointer between
    // mousedown and contextmenu. A selection that did not exist on press
    // must be cleared rather than blocking our link menu.
    let cleared_after = evaluate(
        &page,
        "var span = document.querySelector('#m-one .body').shadowRoot.querySelector('#tracked span');\
         var sel = window.getSelection(); sel.removeAllRanges();\
         span.dispatchEvent(new MouseEvent('mousedown',{bubbles:true,cancelable:true,composed:true,button:2,clientX:24,clientY:30}));\
         sel.setBaseAndExtent(span.firstChild, 0, span.firstChild, span.firstChild.length);\
         span.dispatchEvent(new MouseEvent('contextmenu',{bubbles:true,cancelable:true,composed:true,clientX:24,clientY:30}));\
         String(window.mailrsHasSelection([span, span.parentNode, span.getRootNode()]))",
    )
    .await;
    wait_until(|| link_asked.borrow().len() > before_links).await;
    window.close();
    assert_eq!(
        cleared_after, "false",
        "auto-selection created by right-click is cleared"
    );
    assert_eq!(
        link_asked.borrow().len(),
        before_links + 1,
        "auto-selection created after right-mousedown still opens the link menu"
    );
    assert_eq!(
        menu_asked.borrow().len(),
        before_menus,
        "link menu still takes precedence over message menu"
    );
}
