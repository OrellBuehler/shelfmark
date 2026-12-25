use serde_json::Value;

use crate::client::{echo, http, secure, text};
use crate::identity::Account;
use crate::sign::{Signer, signature_headers};
use crate::{Error, Result};

const RESPONSE_GROUPS: &str = "category_ladders,contributors,media,product_attrs,product_desc,product_extended_attrs,rating,series";
const IMAGE_SIZES: &str = "500,1215";

#[derive(Clone, Debug, PartialEq)]
pub struct Product {
    pub json: Value,
    pub cover_url: Option<String>,
    pub genres: Vec<String>,
}

fn largest_cover(images: &Value) -> Option<String> {
    images
        .as_object()?
        .iter()
        .filter_map(|(size, url)| Some((size.trim().parse::<u32>().ok()?, url.as_str()?.trim())))
        .filter(|(_, url)| secure(url))
        .max_by_key(|(size, _)| *size)
        .map(|(_, url)| url.to_string())
}

fn genres(product: &Value) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for ladder in product["category_ladders"].as_array().into_iter().flatten() {
        for step in ladder["ladder"].as_array().into_iter().flatten() {
            if let Some(name) = text(step, "name")
                && !out.contains(&name)
            {
                out.push(name);
            }
        }
    }
    out
}

pub fn parse_product(body: &Value) -> Option<Product> {
    let json = [&body["product"], &body["item"], &body["products"][0]]
        .into_iter()
        .find(|p| p.is_object())?
        .clone();
    Some(Product {
        cover_url: largest_cover(&json["product_images"]),
        genres: genres(&json),
        json,
    })
}

async fn request_at(base: &str, signer: &Signer, asin: &str) -> Result<Product> {
    if asin.is_empty() || !asin.bytes().all(|b| b.is_ascii_alphanumeric()) {
        return Err(Error::Unavailable(format!(
            "{asin:?} is not an Audible title id"
        )));
    }
    let path = format!(
        "/1.0/catalog/products/{asin}?response_groups={RESPONSE_GROUPS}&image_sizes={IMAGE_SIZES}"
    );
    let mut request = http()?
        .get(format!("{base}{path}"))
        .header("Accept", "application/json");
    for (name, value) in signature_headers(signer, "GET", &path, "")? {
        request = request.header(name, value);
    }
    let response = request.send().await?;
    let status = response.status();
    if !status.is_success() {
        let message = echo(&response.text().await.unwrap_or_default());
        return Err(Error::Api {
            status: status.as_u16(),
            message,
        });
    }
    let body: Value = response.json().await?;
    parse_product(&body).ok_or_else(|| Error::BadResponse("the answer holds no product".into()))
}

pub async fn fetch_product(account: &Account, asin: &str) -> Result<Product> {
    let (domain, signer) = account.session()?;
    request_at(&format!("https://api.audible.{domain}"), &signer, asin).await
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::identity::parse_libation;
    use crate::testserver::{reply, reply_json, serve};

    const ASIN: &str = "B01GSIZ5AC";

    fn signer() -> Signer {
        let pem = format!(
            "-----BEGIN RSA {0}-----\n{1}\n-----END RSA {0}-----\n",
            "PRIVATE KEY",
            include_str!("../tests/test_key.txt").trim()
        );
        Signer::new(&pem, "{enc:token}").unwrap()
    }

    fn product() -> Value {
        json!({
            "asin": ASIN,
            "title": "Ego Is the Enemy",
            "product_images": {
                "500": "https://m.media-amazon.com/images/I/x._SL500_.jpg",
                "1215": "https://m.media-amazon.com/images/I/x._SL1215_.jpg",
                "252": "https://m.media-amazon.com/images/I/x._SL252_.jpg"
            },
            "category_ladders": [
                {"root": "Genres", "ladder": [{"id": "1", "name": "Self Development"}, {"id": "2", "name": "Success"}]},
                {"root": "Genres", "ladder": [{"id": "1", "name": "Self Development"}, {"id": "3", "name": "Motivational"}]}
            ]
        })
    }

    #[test]
    fn picks_the_largest_cover_and_flattens_the_categories() {
        let parsed = parse_product(&json!({"product": product()})).unwrap();
        assert_eq!(
            parsed.cover_url.as_deref(),
            Some("https://m.media-amazon.com/images/I/x._SL1215_.jpg")
        );
        assert_eq!(
            parsed.genres,
            ["Self Development", "Success", "Motivational"]
        );
        assert_eq!(parsed.json["title"], "Ego Is the Enemy");
        assert!(parse_product(&json!({"item": product()})).is_some());
        assert!(parse_product(&json!({"products": [product()]})).is_some());
    }

    #[test]
    fn tolerates_a_bare_product() {
        let parsed = parse_product(&json!({"product": {"asin": ASIN, "product_images": {"500": "http://insecure/x.jpg", "big": "https://x/y.jpg"}}})).unwrap();
        assert_eq!(parsed.cover_url, None);
        assert!(parsed.genres.is_empty());
        assert!(parse_product(&json!({"product": "nope"})).is_none());
        assert!(parse_product(&json!({})).is_none());
    }

    #[tokio::test]
    async fn requests_a_signed_catalog_product() {
        let server =
            serve(|_, _, stream| reply_json(stream, "200 OK", &json!({"product": product()})));
        let found = request_at(&server.base, &signer(), ASIN).await.unwrap();
        assert!(found.cover_url.unwrap().contains("1215"));
        let requests = server.requests();
        assert_eq!(requests.len(), 1);
        assert_eq!(requests[0].method, "GET");
        assert!(
            requests[0]
                .target
                .starts_with("/1.0/catalog/products/B01GSIZ5AC?")
        );
        assert!(requests[0].target.contains("image_sizes=500,1215"));
        assert!(requests[0].header("x-adp-signature").is_some());
        assert_eq!(requests[0].header("x-adp-token"), Some("{enc:token}"));
    }

    #[tokio::test]
    async fn a_redirect_from_the_api_is_an_error_and_is_not_followed() {
        let elsewhere =
            serve(|_, _, stream| reply_json(stream, "200 OK", &json!({"product": product()})));
        let target = format!("{}/steal", elsewhere.base);
        let server = serve(move |_, _, stream| {
            reply(
                stream,
                "302 Found",
                &[("Location", target.clone())],
                b"moved",
            )
        });
        let error = request_at(&server.base, &signer(), ASIN).await.unwrap_err();
        assert!(matches!(error, Error::Api { status: 302, .. }), "{error:?}");
        assert!(elsewhere.requests().is_empty());
    }

    #[tokio::test]
    async fn echoed_error_text_hides_customer_ids() {
        let server = serve(|_, _, stream| {
            reply(
                stream,
                "500 Internal Server Error",
                &[],
                b"failed for [A2ABCDEFGHIJKL]",
            )
        });
        let Err(Error::Api { message, .. }) = request_at(&server.base, &signer(), ASIN).await
        else {
            panic!("expected an api error")
        };
        assert!(
            message.contains("[##############]") && !message.contains("A2ABCDEFGHIJKL"),
            "{message}"
        );
    }

    #[tokio::test]
    async fn reports_refusals_and_odd_answers() {
        let server = serve(|n, _, stream| match n {
            0 => reply(
                stream,
                "404 Not Found",
                &[],
                b"{\"message\":\"nothing here\"}",
            ),
            _ => reply_json(stream, "200 OK", &json!({"unexpected": true})),
        });
        let first = request_at(&server.base, &signer(), ASIN).await.unwrap_err();
        assert!(matches!(first, Error::Api { status: 404, .. }), "{first}");
        let second = request_at(&server.base, &signer(), ASIN).await.unwrap_err();
        assert!(matches!(second, Error::BadResponse(_)), "{second}");
        let third = request_at(&server.base, &signer(), "../x")
            .await
            .unwrap_err();
        assert!(matches!(third, Error::Unavailable(_)), "{third}");
        let account = parse_libation(r#"{"Accounts":[{"AccountId":"a","AccountName":"A","IdentityTokens":{"LocaleName":"mars","AdpToken":{"Value":"t"},"PrivateKey":{"Value":"k"}}}]}"#)
            .unwrap()
            .remove(0);
        assert!(matches!(
            fetch_product(&account, ASIN).await,
            Err(Error::Account(_))
        ));
    }
}
