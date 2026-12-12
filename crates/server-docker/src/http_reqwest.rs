use async_trait::async_trait;
use serde_json::Value;
use std::time::Duration;
use std::net::IpAddr;
use tagebot_core::error::{AppError, AppResult};
use tagebot_core::traits::HttpClient;

pub struct ReqwestHttpClient {
    client: reqwest::Client,
}

impl ReqwestHttpClient {
    pub fn new() -> Self {
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(35))
            .build()
            .expect("failed to build reqwest client");
        Self { client }
    }
}

#[async_trait]
impl HttpClient for ReqwestHttpClient {
    async fn post_ai_json(&self, url:&str, key:&str, body:&Value)->AppResult<Value> {
        let parsed=reqwest::Url::parse(url).map_err(|_|AppError::BadRequest("AI 接口地址无效".into()))?;
        let host=parsed.host_str().ok_or_else(||AppError::BadRequest("AI 接口缺少域名".into()))?;
        if parsed.scheme()!="https" || !parsed.username().is_empty() || parsed.password().is_some() || parsed.fragment().is_some()
            || host.parse::<IpAddr>().is_ok() || host.eq_ignore_ascii_case("localhost") || host.to_ascii_lowercase().ends_with(".localhost") {
            return Err(AppError::BadRequest("AI 接口必须是公网 HTTPS 域名".into()));
        }
        let port=parsed.port_or_known_default().ok_or_else(||AppError::BadRequest("AI 接口端口无效".into()))?;
        let addresses:Vec<_>=tokio::time::timeout(Duration::from_secs(5),tokio::net::lookup_host((host,port))).await
            .map_err(|_|AppError::Telegram("AI 接口域名解析超时".into()))?
            .map_err(|_|AppError::Telegram("AI 接口域名解析失败".into()))?.collect();
        if addresses.is_empty() || addresses.iter().any(|address|!public_ip(address.ip())) {
            return Err(AppError::BadRequest("AI 接口域名必须只解析到公网地址".into()));
        }
        // Pin the checked DNS results and reject redirects and proxies so the
        // provider cannot redirect or rebind requests to an internal service.
        let client=reqwest::Client::builder().no_proxy().redirect(reqwest::redirect::Policy::none())
            .resolve_to_addrs(host,&addresses).timeout(Duration::from_secs(20)).build()
            .map_err(|_|AppError::Telegram("AI 接口客户端初始化失败".into()))?;
        let mut response=client.post(parsed).bearer_auth(key).json(body).send().await
            .map_err(|_|AppError::Telegram("AI 接口连接失败或超时".into()))?;
        if !response.status().is_success() {return Err(AppError::Telegram(format!("AI 接口返回 HTTP {}",response.status().as_u16())));}
        if response.content_length().is_some_and(|length|length>1_048_576) {return Err(AppError::Telegram("AI 接口响应过大".into()));}
        let mut bytes=Vec::new();
        while let Some(chunk)=response.chunk().await.map_err(|_|AppError::Telegram("AI 接口响应读取失败".into()))? {
            if bytes.len()+chunk.len()>1_048_576 {return Err(AppError::Telegram("AI 接口响应过大".into()));}
            bytes.extend_from_slice(&chunk);
        }
        serde_json::from_slice(&bytes).map_err(|_|AppError::Telegram("AI 接口响应格式无效".into()))
    }
    async fn post_json(&self, url: &str, body: &Value) -> AppResult<Value> {
        let resp = self
            .client
            .post(url)
            .json(body)
            .send()
            .await
            // Telegram embeds the bot token in the request URL. reqwest errors
            // can include that URL, so never propagate it to logs or clients.
            .map_err(|e| AppError::Telegram(format!("HTTP POST failed: {}", e.without_url())))?;
        resp.json::<Value>()
            .await
            .map_err(|e| AppError::Telegram(format!("JSON decode failed: {}", e.without_url())))
    }

    async fn get_json(&self, url: &str) -> AppResult<Value> {
        let resp = self
            .client
            .get(url)
            .send()
            .await
            .map_err(|e| AppError::Telegram(format!("HTTP GET failed: {}", e.without_url())))?;
        resp.json::<Value>()
            .await
            .map_err(|e| AppError::Telegram(format!("JSON decode failed: {}", e.without_url())))
    }
}

fn public_ip(ip:IpAddr)->bool {
    match ip {
        IpAddr::V4(ip)=>{
            let [a,b,c,_]=ip.octets();
            !(a==0 || a==10 || a==127 || a>=224 || (a==100 && (64..=127).contains(&b))
                || (a==169 && b==254) || (a==172 && (16..=31).contains(&b)) || (a==192 && b==168)
                || (a==192 && b==0) || (a==192 && b==88 && c==99) || (a==198 && (b==18 || b==19))
                || (a==198 && b==51 && c==100) || (a==203 && b==0 && c==113))
        },
        IpAddr::V6(ip)=>{let s=ip.segments(); s[0] & 0xe000 == 0x2000 && s[0]!=0x2002 && !(s[0]==0x2001 && (s[1]==0 || s[1]==0xdb8))},
    }
}

#[cfg(test)]
mod ai_transport_tests {
    use super::public_ip;
    #[test]
    fn blocks_private_reserved_and_ipv4_mapped_targets() {
        for ip in ["127.0.0.1","10.1.2.3","172.16.0.1","192.168.1.1","169.254.169.254","100.64.0.1","::1","::ffff:127.0.0.1","fc00::1","fe80::1","2001:db8::1","2002:0a00:0001::1"] {
            assert!(!public_ip(ip.parse().unwrap()),"must reject {ip}");
        }
        for ip in ["8.8.8.8","1.1.1.1","2606:4700:4700::1111"] {assert!(public_ip(ip.parse().unwrap()),"must allow {ip}");}
    }
}
