// CORS 中间件
use axum::http::{HeaderValue, Method};
use tower_http::cors::{AllowOrigin, Any, CorsLayer};

/// 创建 CORS layer
pub fn cors_layer(security: &crate::proxy::ProxySecurityConfig) -> Result<CorsLayer, String> {
    let allowed = if security.allow_lan_access {
        let origins = security
            .cors_allowed_origins
            .iter()
            .map(|origin| HeaderValue::from_str(origin))
            .collect::<Result<Vec<_>, _>>()
            .map_err(|_| "Invalid CORS origin")?;
        AllowOrigin::list(origins)
    } else {
        AllowOrigin::any()
    };
    Ok(CorsLayer::new()
        .allow_origin(allowed)
        .allow_methods([
            Method::GET,
            Method::POST,
            Method::PUT,
            Method::DELETE,
            Method::HEAD,
            Method::OPTIONS,
            Method::PATCH,
        ])
        .allow_headers(Any)
        .allow_credentials(false)
        .max_age(std::time::Duration::from_secs(3600)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_cors_layer_creation() {
        let security = crate::proxy::ProxySecurityConfig::from_proxy_config(&Default::default());
        let _layer = cors_layer(&security).unwrap();
        // Layer 创建成功
        assert!(true);
    }
}
