//! Strips recognized tracking query parameters from web links.
//!
//! Unambiguous trackers (`utm_*`, `fbclid`, `gclid`, newsletter IDs) are
//! stripped on any host; short or ambiguous names (`si`, `s`, `t`, `ref`,
//! `trk`, `source`) only on the domains that use them for tracking. GitHub's
//! `notification_referrer_id` is left alone so opened issue and PR links keep
//! the notification toolbar.

use crate::link_safety::{hidden, site_of};
use percent_encoding::percent_decode_str;
use std::borrow::Cow;
use url::{Position, Url};

fn is_global_param(key: &str) -> bool {
    matches!(
        key,
        // Google Analytics and Google Ads.
        "_ga"
            | "_gl"
            | "_gac"
            | "_gcl_au"
            | "_gcl_aw"
            | "_gcl_dc"
            | "gclid"
            | "gclsrc"
            | "dclid"
            | "wbraid"
            | "gbraid"
            | "gad_source"
            | "gad_campaignid"
            | "srsltid"
            // Meta (Facebook and Instagram).
            | "fbclid"
            | "fb_action_ids"
            | "fb_action_types"
            | "fb_ref"
            | "fb_source"
            | "igshid"
            | "igsh"
            | "ig_rid"
            // Microsoft, LinkedIn, X, TikTok, Reddit, Pinterest, Snapchat.
            | "msclkid"
            | "li_fat_id"
            | "twclid"
            | "__twitter_impression"
            | "ttclid"
            | "rdt_cid"
            | "epik"
            | "sccid"
            // Yahoo and Yandex.
            | "guccounter"
            | "guce_referrer"
            | "guce_referrer_sig"
            | "yclid"
            | "ymclid"
            | "ysclid"
            | "_openstat"
            // Email marketing and newsletter platforms.
            | "mc_cid"
            | "mc_eid"
            | "_hsenc"
            | "_hsmi"
            | "__hsfp"
            | "__hssc"
            | "__hstc"
            | "hsctatracking"
            | "mkt_tok" // needed for Marketo unsubscribe links
            | "_ke"
            | "_kx"
            | "vgo_ee"
            | "_bhlid"
            | "ck_subscriber_id"
            | "ml_subscriber"
            | "ml_subscriber_hash"
            | "oly_anon_id"
            | "oly_enc_id"
            | "vero_id"
            | "vero_conv"
            | "__s"
            | "_bta_tid"
            | "_bta_c"
            | "trk_contact"
            | "trk_msg"
            | "trk_module"
            | "trk_sid"
            | "dm_i"
            | "sfmc_id"
            | "sfmc_activityid"
            | "sfmc_sub"
            | "spjobid"
            | "spmailingid"
            | "spreportid"
            | "spuserid"
            | "elqaid"
            | "elqak"
            | "elqat"
            | "elqcampaignid"
            | "elqtrack"
            | "elqtrackid"
            | "sc_cid"
            | "sc_lid"
            | "sc_uid"
            | "sc_llid"
            | "sc_eh"
            | "ss_source"
            | "ss_campaign_id"
            | "ss_email_id"
            | "ss_campaign_name"
            | "ss_campaign_sent_date"
            | "mi_u"
            | "mi_ecmp"
            | "nr_email_referer"
            | "oft_id"
            | "oft_k"
            | "oft_lk"
            | "oft_d"
            | "oft_c"
            | "oft_ck"
            | "oft_ids"
            | "oft_sk"
            // Substack.
            | "triedredirect"
            | "isfreemail"
            // Matomo / Piwik and internal campaign parameters.
            | "pk_campaign"
            | "pk_cid"
            | "pk_content"
            | "pk_keyword"
            | "pk_kwd"
            | "pk_medium"
            | "pk_source"
            | "pk_vid"
            | "itm_campaign"
            | "itm_content"
            | "itm_medium"
            | "itm_source"
            | "itm_term"
            // Analytics, attribution and affiliate networks.
            | "s_cid"
            | "s_kwcid"
            | "ef_id"
            | "_branch_match_id"
            | "_branch_referrer"
            | "irclickid"
            | "irgwc"
            | "cjevent"
            | "cjdata"
            | "ranmid"
            | "raneaid"
            | "ransiteid"
            | "zanpid"
            | "awc"
            | "oborigurl"
            | "ob_click_id"
            | "tblci"
            | "wickedid"
            | "rb_clickid"
            | "wt_mc"
            | "wt.mc_id"
            | "wt.mc_ev"
            | "wt.srch"
            | "ns_source"
            | "ns_mchannel"
            | "ns_campaign"
            | "ns_linkname"
            | "ns_fee"
            | "at_medium"
            | "at_campaign"
            | "at_custom1"
            | "at_custom2"
            | "at_custom3"
            | "at_custom4"
            | "at_creation"
            | "at_variant"
            | "at_format"
            | "at_general_placement"
            | "at_detail_placement"
            | "at_ptr_name"
            | "at_emailtype"
            | "at_recipient_id"
            | "at_recipient_list"
            | "xtor"
            | "ncid"
    )
}

/// What a body link can copy: a web link (with its cleaned form when trackers
/// were removed) or an email address from a `mailto:` link.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LinkCopy {
    Web {
        site: String,
        url: String,
        without_trackers: Option<String>,
    },
    Mailto(String),
}

/// Inspects a link `href` from a message body. Returns `None` for non-web,
/// non-`mailto` addresses and malformed links.
pub fn inspect(href: &str) -> Option<LinkCopy> {
    let url = Url::parse(href.trim()).ok()?;
    match url.scheme() {
        "http" | "https" => {
            let site = site_of(&url)?;
            let without_trackers = strip_url(&url, site);
            let site = site.to_string();
            Some(LinkCopy::Web {
                site,
                url: url.into(),
                without_trackers,
            })
        }
        "mailto" => {
            let decoded = match percent_decode_str(url.path()).decode_utf8().ok()? {
                path if !path.trim().is_empty() => path,
                _ => mailto_query_to(&url)?,
            };
            let trimmed = decoded.trim();
            if trimmed.is_empty() || trimmed.chars().any(hidden) {
                return None;
            }
            Some(LinkCopy::Mailto(trimmed.to_owned()))
        }
        _ => None,
    }
}

fn mailto_query_to(url: &Url) -> Option<Cow<'_, str>> {
    let query = url.query()?;
    for pair in query.split('&') {
        let Some((raw_key, raw_value)) = pair.split_once('=') else {
            continue;
        };
        if raw_key.eq_ignore_ascii_case("to") {
            let decoded = percent_decode_str(raw_value).decode_utf8().ok()?;
            if !decoded.trim().is_empty() {
                return Some(decoded);
            }
        }
    }
    None
}

fn strip_url(url: &Url, site: &str) -> Option<String> {
    let query = url.query().filter(|q| !q.is_empty())?;
    let host = url.host_str().unwrap_or("").trim_end_matches('.');
    let site_rule = SiteRule::for_host(host, site);
    let mut out: Option<String> = None;
    let mut has_param = false;
    let mut offset = 0;

    let mut append = |buf: &mut String, pair: &str| {
        buf.push(if has_param { '&' } else { '?' });
        buf.push_str(pair);
        has_param = true;
    };

    for pair in query.split('&') {
        let pair_start = offset;
        offset += pair.len() + 1;
        if pair.is_empty() {
            continue;
        }
        let raw_key = pair.split_once('=').map_or(pair, |(key, _)| key);
        let key = decode_key(raw_key);
        if !key.is_empty() && is_tracker(site_rule, &key) {
            if out.is_none() {
                let mut buf = String::with_capacity(url.as_str().len());
                buf.push_str(&url[..Position::AfterPath]);
                for kept in query[..pair_start].split('&').filter(|p| !p.is_empty()) {
                    append(&mut buf, kept);
                }
                out = Some(buf);
            }
        } else if let Some(buf) = &mut out {
            append(buf, pair);
        }
    }

    out.map(|mut buf| {
        buf.push_str(&url[Position::AfterQuery..]);
        buf
    })
}

fn decode_key(raw_key: &str) -> Cow<'_, str> {
    if !raw_key
        .bytes()
        .any(|b| b == b'%' || b == b'+' || b.is_ascii_uppercase())
    {
        return Cow::Borrowed(raw_key);
    }
    let mut decoded = if raw_key.as_bytes().contains(&b'+') {
        percent_decode_str(&raw_key.replace('+', " "))
            .decode_utf8_lossy()
            .into_owned()
    } else {
        percent_decode_str(raw_key).decode_utf8_lossy().into_owned()
    };
    decoded.make_ascii_lowercase();
    Cow::Owned(decoded)
}

fn is_tracker(site_rule: Option<SiteRule>, key: &str) -> bool {
    key.starts_with("utm_")
        || key.starts_with("mtm_")
        || key.starts_with("hsa_")
        || key.starts_with("bsft_")
        || is_global_param(key)
        || site_rule.is_some_and(|rule| rule.is_tracker(key))
}

#[derive(Clone, Copy)]
enum SiteRule {
    YouTube,
    Spotify,
    Twitter,
    Amazon,
    LinkedIn,
    Reddit,
    Facebook,
    Substack,
    Ebay,
    Medium,
    TikTok,
}

impl SiteRule {
    fn for_host(host: &str, site: &str) -> Option<Self> {
        match site {
            "youtube.com" | "youtu.be" | "youtube-nocookie.com" => Some(Self::YouTube),
            "spotify.com" => Some(Self::Spotify),
            "twitter.com" | "x.com" => {
                host_is_one_of(host, site, &["www", "mobile", "m"]).then_some(Self::Twitter)
            }
            "linkedin.com" => Some(Self::LinkedIn),
            "reddit.com" => Some(Self::Reddit),
            "facebook.com" | "fb.com" | "fb.watch" => Some(Self::Facebook),
            "substack.com" => Some(Self::Substack),
            "medium.com" => Some(Self::Medium),
            "tiktok.com" => Some(Self::TikTok),
            _ if site
                .strip_prefix("amazon.")
                .is_some_and(is_amazon_storefront_tld) =>
            {
                host_is_one_of(host, site, &["www", "smile", "m"]).then_some(Self::Amazon)
            }
            _ if site
                .strip_prefix("ebay.")
                .is_some_and(is_ebay_storefront_tld) =>
            {
                host_is_one_of(host, site, &["www", "m"]).then_some(Self::Ebay)
            }
            _ => None,
        }
    }

    fn is_tracker(self, key: &str) -> bool {
        match self {
            Self::YouTube => matches!(
                key,
                "si" | "pp" | "feature" | "embeds_referring_origin" | "source_ve_path"
            ),
            Self::Spotify => matches!(key, "si" | "sp_cid" | "dlsi" | "pi" | "referral"),
            Self::Twitter => matches!(key, "s" | "t" | "ref_src" | "ref_url" | "refsrc"),
            Self::Amazon => {
                key.starts_with("pf_rd_")
                    || key.starts_with("pd_rd_")
                    || matches!(
                        key,
                        "tag"
                            | "ref"
                            | "ref_"
                            | "refrid"
                            | "qid"
                            | "sr"
                            | "sprefix"
                            | "spia"
                            | "crid"
                            | "dib"
                            | "dib_tag"
                            | "linkcode"
                            | "linkid"
                            | "camp"
                            | "creative"
                            | "creativeasin"
                            | "ascsubtag"
                            | "content-id"
                    )
            }
            Self::LinkedIn => matches!(
                key,
                "trk"
                    | "trkemail"
                    | "trkinfo"
                    | "lipi"
                    | "licu"
                    | "midtoken"
                    | "midsig"
                    | "eid"
                    | "otptoken"
                    | "originalsubdomain"
                    | "original_referer"
                    | "originalreferer"
                    | "refid"
                    | "trackingid"
                    | "rcm"
            ),
            Self::Reddit => matches!(
                key,
                "share_id"
                    | "rdt"
                    | "correlation_id"
                    | "ref_campaign"
                    | "ref_source"
                    | "$deep_link"
                    | "$3p"
                    | "$original_url"
            ),
            Self::Facebook => {
                key.starts_with("__cft__")
                    || key.starts_with("__xts__")
                    || matches!(key, "mibextid" | "__tn__")
            }
            Self::Substack => key == "r",
            Self::Ebay => matches!(
                key,
                "_trkparms"
                    | "_trksid"
                    | "mkcid"
                    | "mkrid"
                    | "campid"
                    | "toolid"
                    | "mkevt"
                    | "customid"
                    | "amdata"
            ),
            Self::Medium => key == "source",
            Self::TikTok => matches!(
                key,
                "_t" | "_r"
                    | "_d"
                    | "u_code"
                    | "sec_user_id"
                    | "sec_uid"
                    | "user_id"
                    | "share_app_name"
                    | "share_iid"
                    | "share_region"
                    | "social_share_type"
                    | "ug_btm"
                    | "is_from_webapp"
                    | "sender_device"
                    | "embed_source"
                    | "referer_url"
                    | "referer_video_id"
                    | "refer"
                    | "trackparams"
            ),
        }
    }
}

fn is_amazon_storefront_tld(tld: &str) -> bool {
    matches!(
        tld,
        "ae" | "ca"
            | "cn"
            | "co.jp"
            | "co.uk"
            | "co.za"
            | "com"
            | "com.au"
            | "com.be"
            | "com.br"
            | "com.mx"
            | "com.tr"
            | "de"
            | "eg"
            | "es"
            | "fr"
            | "ie"
            | "in"
            | "it"
            | "nl"
            | "pl"
            | "sa"
            | "se"
            | "sg"
    )
}

fn is_ebay_storefront_tld(tld: &str) -> bool {
    matches!(
        tld,
        "at" | "be"
            | "ca"
            | "ch"
            | "co.uk"
            | "com"
            | "com.au"
            | "com.hk"
            | "com.my"
            | "com.sg"
            | "de"
            | "es"
            | "fr"
            | "ie"
            | "it"
            | "nl"
            | "ph"
            | "pl"
    )
}

// Matches the apex domain or listed single-label subdomains (skips e.g.
// docs.aws.amazon.com and developer.x.com for site-scoped rules).
fn host_is_one_of(host: &str, domain: &str, subdomains: &[&str]) -> bool {
    let Some(prefix) = host.strip_suffix(domain) else {
        return false;
    };
    prefix.is_empty()
        || prefix
            .strip_suffix('.')
            .is_some_and(|sub| subdomains.contains(&sub))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn strip_trackers(href: &str) -> Option<String> {
        match inspect(href)? {
            LinkCopy::Web {
                without_trackers, ..
            } => without_trackers,
            LinkCopy::Mailto(_) => None,
        }
    }

    #[test]
    fn strips_utm_and_common_ad_trackers() {
        assert_eq!(
            strip_trackers(
                "https://example.com/post?utm_source=newsletter&utm_medium=email&utm_campaign=launch"
            )
            .as_deref(),
            Some("https://example.com/post")
        );
        assert_eq!(
            strip_trackers("https://example.com/post?id=42&fbclid=IwAR123&gclid=abc&page=2")
                .as_deref(),
            Some("https://example.com/post?id=42&page=2")
        );
    }

    #[test]
    fn strips_email_marketing_trackers() {
        assert_eq!(
            strip_trackers(
                "https://shop.example/item?sku=9&mc_cid=a1&mc_eid=b2&_hsenc=c3&_hsmi=4&__hstc=1&mkt_tok=d5&_ke=k1&_kx=e6&vgo_ee=v1&_bhlid=b1&xtor=EPR-1&__twitter_impression=true&ck_subscriber_id=7&spMailingID=99"
            )
            .as_deref(),
            Some("https://shop.example/item?sku=9")
        );
    }

    #[test]
    fn matches_parameters_case_insensitively_and_percent_decoded() {
        assert_eq!(
            strip_trackers("https://example.com/a?UTM_SOURCE=Mail&%66bclid=1&keep=yes").as_deref(),
            Some("https://example.com/a?keep=yes")
        );
    }

    #[test]
    fn preserves_non_tracking_encoding_flags_and_fragments() {
        assert_eq!(
            strip_trackers(
                "https://example.com/search?q=hello%20world&raw&utm_source=news#results"
            )
            .as_deref(),
            Some("https://example.com/search?q=hello%20world&raw#results")
        );
        assert_eq!(
            strip_trackers("https://example.com/p?utm_source=news#section?extra=1").as_deref(),
            Some("https://example.com/p#section?extra=1")
        );
        assert_eq!(
            strip_trackers("https://example.com/p?name=caf%C3%A9&gclid=1&id=2#frag?k=v").as_deref(),
            Some("https://example.com/p?name=caf%C3%A9&id=2#frag?k=v")
        );
        assert_eq!(
            strip_trackers("https://example.com/p?q=what?&utm_source=1").as_deref(),
            Some("https://example.com/p?q=what?")
        );
    }

    #[test]
    fn returns_none_when_no_trackers_are_present() {
        for href in [
            "https://example.com/article",
            "https://example.com/?",
            "https://example.com/article?id=42&page=2",
            "https://example.com/item?itm_id=123&pk_id=9&elq=sub-1",
            "https://github.com/c9dev/penguin-mail?ref=main",
            "https://amazon.github.io/repo?ref=main&tag=v1.0",
            "https://docs.aws.amazon.com/sdk/?ref=main&tag=v1",
            "https://us-east-1.console.aws.amazon.com/codesuite/?ref=main",
            "https://developer.amazon.com/docs?tag=keep",
            "https://developer.x.com/docs?s=search&t=1",
            "https://api.x.com/2/tweets?s=1&t=2",
            "https://ebay.vercel.app/app?campid=1",
            "https://developer.ebay.com/docs?campid=1&_trksid=2",
            "https://example.com/watch?t=42&s=query&si=keep&source=docs",
            "https://example.com/callback?ref_url=https%3A%2F%2Fapp.example&ref_src=oauth",
            "mailto:alice@example.com?subject=Hello",
            "mailrs:menu/m1/10/20",
            "#section",
            "not a url",
        ] {
            assert_eq!(strip_trackers(href), None, "{href}");
        }
    }

    #[test]
    fn cleans_empty_segments_when_removing_trackers() {
        assert_eq!(
            strip_trackers("https://example.com/?&utm_source=x&&id=1&").as_deref(),
            Some("https://example.com/?id=1")
        );
    }

    #[test]
    fn domain_scoped_trackers_strip_only_on_their_sites_including_trailing_dots() {
        assert_eq!(
            strip_trackers("https://youtu.be/dQw4w9WgXcQ?si=abc123&t=42").as_deref(),
            Some("https://youtu.be/dQw4w9WgXcQ?t=42")
        );
        assert_eq!(
            strip_trackers("https://youtube.com./watch?v=1&si=abc").as_deref(),
            Some("https://youtube.com./watch?v=1")
        );
        assert_eq!(
            strip_trackers(
                "https://www.youtube-nocookie.com/embed/dQw4w9WgXcQ?si=abc123&source_ve_path=MTI"
            )
            .as_deref(),
            Some("https://www.youtube-nocookie.com/embed/dQw4w9WgXcQ")
        );
        assert_eq!(
            strip_trackers("https://open.spotify.com/track/123?si=deadbeef&sp_cid=abc&dlsi=xyz")
                .as_deref(),
            Some("https://open.spotify.com/track/123")
        );
        assert_eq!(
            strip_trackers(
                "https://x.com/user/status/123?s=20&t=xyz&ref_src=twsrc%5Etfw&ref_url=https%3A%2F%2Fnews.example"
            )
            .as_deref(),
            Some("https://x.com/user/status/123")
        );
        assert_eq!(
            strip_trackers("https://m.twitter.com/user/status/123?s=20&t=xyz").as_deref(),
            Some("https://m.twitter.com/user/status/123")
        );
        assert_eq!(
            strip_trackers(
                "https://www.reddit.com/r/rust/comments/abc/?%24deep_link=true&correlation_id=1&ref_source=email"
            )
            .as_deref(),
            Some("https://www.reddit.com/r/rust/comments/abc/")
        );
        assert_eq!(
            strip_trackers(
                "https://www.tiktok.com/@user/video/123?is_from_webapp=1&sender_device=pc&_r=1"
            )
            .as_deref(),
            Some("https://www.tiktok.com/@user/video/123")
        );
        assert_eq!(
            strip_trackers("https://fb.watch/abc123/?mibextid=xyz").as_deref(),
            Some("https://fb.watch/abc123/")
        );
        assert_eq!(
            strip_trackers(
                "https://www.facebook.com/post/1?__cft__%5B0%5D=AZX&__tn__=%2CO%2CP-R&__xts__%5B0%5D=68"
            )
            .as_deref(),
            Some("https://www.facebook.com/post/1")
        );
        assert_eq!(
            strip_trackers(
                "https://newsletter.example.com/p/post?r=keep&triedRedirect=true&isFreemail=true"
            )
            .as_deref(),
            Some("https://newsletter.example.com/p/post?r=keep")
        );
        assert_eq!(
            strip_trackers(
                "https://www.amazon.co.uk/dp/B000123?pf_rd_r=1&pd_rd_w=2&tag=aff-20&th=1&psc=1"
            )
            .as_deref(),
            Some("https://www.amazon.co.uk/dp/B000123?th=1&psc=1")
        );
        assert_eq!(
            strip_trackers("https://www.ebay.com/itm/123?_trkparms=abc&_trksid=p1&campid=9&var=2")
                .as_deref(),
            Some("https://www.ebay.com/itm/123?var=2")
        );
        assert_eq!(
            strip_trackers(
                "https://www.linkedin.com/in/ada?trk=email&lipi=abc&refId=1&trackingId=2"
            )
            .as_deref(),
            Some("https://www.linkedin.com/in/ada")
        );
        assert_eq!(
            strip_trackers("https://example.substack.com/p/hello?r=123&triedRedirect=true")
                .as_deref(),
            Some("https://example.substack.com/p/hello")
        );
        assert_eq!(
            strip_trackers("https://notyoutube.com/watch?si=keep&feature=keep"),
            None
        );
        assert_eq!(
            strip_trackers("https://amazon.evil.example/dp/1?tag=keep&ref=keep"),
            None
        );
        assert_eq!(
            strip_trackers("https://docs.aws.amazon.com/sdk/?ref=main&utm_source=email").as_deref(),
            Some("https://docs.aws.amazon.com/sdk/?ref=main")
        );
        assert_eq!(
            strip_trackers("https://developer.x.com/docs?s=search&fbclid=abc").as_deref(),
            Some("https://developer.x.com/docs?s=search")
        );
    }

    #[test]
    fn inspect_classifies_web_mailto_and_rejects_control_characters() {
        assert_eq!(
            inspect("https://news.example.com/a?utm_source=x"),
            Some(LinkCopy::Web {
                site: "example.com".to_string(),
                url: "https://news.example.com/a?utm_source=x".to_string(),
                without_trackers: Some("https://news.example.com/a".to_string()),
            })
        );
        assert_eq!(
            inspect("https://example.com/a"),
            Some(LinkCopy::Web {
                site: "example.com".to_string(),
                url: "https://example.com/a".to_string(),
                without_trackers: None,
            })
        );
        assert_eq!(
            inspect("http://192.168.0.1/status?utm_source=x"),
            Some(LinkCopy::Web {
                site: "192.168.0.1".to_string(),
                url: "http://192.168.0.1/status?utm_source=x".to_string(),
                without_trackers: Some("http://192.168.0.1/status".to_string()),
            })
        );
        assert_eq!(
            inspect("mailto:alice@example.com?subject=Hi"),
            Some(LinkCopy::Mailto("alice@example.com".to_string()))
        );
        assert_eq!(
            inspect("mailto:?to=alice@example.com&subject=Hi"),
            Some(LinkCopy::Mailto("alice@example.com".to_string()))
        );
        assert_eq!(
            inspect("mailto:dana+news@example.com"),
            Some(LinkCopy::Mailto("dana+news@example.com".to_string()))
        );
        assert_eq!(
            inspect("mailto:dana%2Btag@example.com"),
            Some(LinkCopy::Mailto("dana+tag@example.com".to_string()))
        );
        // Non-hex sequences like %+0 stay literal instead of decoding to NUL.
        assert_eq!(
            inspect("mailto:alice%+0@example.com"),
            Some(LinkCopy::Mailto("alice%+0@example.com".to_string()))
        );
        assert_eq!(inspect("mailto:alice%00bob@example.com"), None);
        assert_eq!(inspect("mailto:alice%0A@example.com"), None);
        assert_eq!(inspect("mailto:alice%C2%85@example.com"), None);
        assert_eq!(inspect("mailto:alice%FF@example.com"), None);
        assert_eq!(inspect("mailto:alice\u{202e}bob@example.com"), None);
        assert_eq!(inspect("mailto:?subject=Hi"), None);
        assert_eq!(inspect("mailrs:toggle/m1"), None);
        assert_eq!(inspect("javascript:alert(1)"), None);
    }
}
