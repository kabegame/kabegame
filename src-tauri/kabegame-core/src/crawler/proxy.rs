//! 代理配置：环境变量 + Windows 注册表系统代理 + Linux 桌面代理设置
//!
//! 优先读取 HTTP_PROXY/HTTPS_PROXY 等环境变量；
//! 在 Windows 上，当环境变量未设置时，读取注册表中的系统代理配置
//! (HKCU\Software\Microsoft\Windows\CurrentVersion\Internet Settings)。
//! Linux 桌面的代理设置（GNOME / KDE）不在这里读，而是由 [`export_desktop_proxy_env`]
//! 在进程启动时写进环境变量：这样连不经本模块、直接用 reqwest 缺省客户端的地方
//! （Steam 登录、steam-vent 取服务器列表等）也走同一个代理。

use std::sync::OnceLock;

/// 启动时按桌面设置补上的代理，供日志说明来源。
static DESKTOP_PROXY_NOTE: OnceLock<String> = OnceLock::new();

/// Linux：进程环境里没有代理变量时，把桌面的手动代理设置（GNOME 的 `org.gnome.system.proxy`、
/// KDE 的 `kioslaverc`）写进本进程的 `HTTP_PROXY` / `HTTPS_PROXY` / `NO_PROXY`（大小写各一份）。
///
/// 从桌面菜单启动的程序拿不到这些变量，而 reqwest 在 Linux 上只认环境变量，
/// 不补的话所有请求都直连。只认手动代理，自动配置（PAC / WPAD）与 SOCKS 不支持；
/// 设置在启动时读一次，改了要重启应用。其它平台什么都不做。
///
/// 必须在 `main()` 最开头、起别的线程之前调用：改环境变量与别的线程读环境变量并发是未定义行为，
/// 而且 reqwest 第一次建客户端时就把系统代理缓存下来了。
pub fn export_desktop_proxy_env() {
    #[cfg(target_os = "linux")]
    linux_desktop::export();
}

/// [`export_desktop_proxy_env`] 补上了代理时返回说明（来源与地址），否则 `None`。
pub fn desktop_proxy_note() -> Option<&'static str> {
    DESKTOP_PROXY_NOTE.get().map(String::as_str)
}

/// 代理配置：代理 URL 与直连排除列表
#[derive(Default)]
pub struct ProxyConfig {
    /// 代理 URL，如 `http://127.0.0.1:7890`。HTTPS 请求也应通过 HTTP 协议连接代理。
    pub proxy_url: Option<String>,
    /// 直连排除列表，逗号分隔（NO_PROXY 语义）
    pub no_proxy: Option<String>,
}

/// 获取代理配置：优先环境变量，Windows 上环境变量未设置时读取注册表系统代理。
pub fn get_proxy_config() -> ProxyConfig {
    // 1. 环境变量
    let proxy_url = std::env::var("HTTP_PROXY")
        .or_else(|_| std::env::var("http_proxy"))
        .or_else(|_| std::env::var("HTTPS_PROXY"))
        .or_else(|_| std::env::var("https_proxy"))
        .ok()
        .filter(|s| !s.trim().is_empty());

    let no_proxy = std::env::var("NO_PROXY")
        .or_else(|_| std::env::var("no_proxy"))
        .ok()
        .filter(|s| !s.trim().is_empty());

    if proxy_url.is_some() {
        return ProxyConfig {
            proxy_url,
            no_proxy,
        };
    }

    // 2. Windows 注册表系统代理
    #[cfg(target_os = "windows")]
    {
        if let Some(reg_proxy) = get_windows_system_proxy() {
            let reg_no_proxy = get_windows_proxy_override();
            return ProxyConfig {
                proxy_url: Some(reg_proxy),
                no_proxy: reg_no_proxy.or(no_proxy),
            };
        }
    }

    ProxyConfig {
        proxy_url: None,
        no_proxy,
    }
}

/// Windows：从注册表读取系统代理地址。
/// 路径：HKCU\Software\Microsoft\Windows\CurrentVersion\Internet Settings
/// ProxyEnable=1 时读取 ProxyServer，解析为 http://host:port 格式。
#[cfg(target_os = "windows")]
fn get_windows_system_proxy() -> Option<String> {
    use winreg::RegKey;

    let hkcu = RegKey::predef(winreg::enums::HKEY_CURRENT_USER);
    let settings = hkcu
        .open_subkey("Software\\Microsoft\\Windows\\CurrentVersion\\Internet Settings")
        .ok()?;

    let enabled: u32 = settings.get_value("ProxyEnable").ok()?;
    if enabled != 1 {
        return None;
    }

    let server: String = settings.get_value("ProxyServer").ok()?;
    let server = server.trim();
    if server.is_empty() {
        return None;
    }

    // 解析 ProxyServer 格式：
    // - http=127.0.0.1:7890;https=127.0.0.1:7890
    // - 127.0.0.1:7890
    let host_port = if let Some(idx) = server.find("https=") {
        let after = &server[idx + 6..];
        after.split(';').next().unwrap_or(after).trim()
    } else if let Some(idx) = server.find("http=") {
        let after = &server[idx + 5..];
        after.split(';').next().unwrap_or(after).trim()
    } else {
        server.split(';').next().unwrap_or(server).trim()
    };

    if host_port.is_empty() {
        return None;
    }

    // HTTPS 请求连接代理时应使用 http://，由代理做 CONNECT 隧道
    Some(format!(
        "http://{}",
        host_port
            .trim_start_matches("http://")
            .trim_start_matches("https://")
    ))
}

/// Windows：从注册表读取 ProxyOverride（直连排除列表）。
#[cfg(target_os = "windows")]
fn get_windows_proxy_override() -> Option<String> {
    use winreg::RegKey;

    let hkcu = RegKey::predef(winreg::enums::HKEY_CURRENT_USER);
    let settings = hkcu
        .open_subkey("Software\\Microsoft\\Windows\\CurrentVersion\\Internet Settings")
        .ok()?;

    let override_val: String = settings.get_value("ProxyOverride").ok()?;
    let override_val = override_val.trim();
    if override_val.is_empty() {
        return None;
    }

    // ProxyOverride 使用分号分隔，NO_PROXY 使用逗号，转换为逗号
    let normalized = override_val.replace(';', ",");
    Some(normalized)
}

/// Linux 桌面（GNOME / KDE）的手动代理设置 → 环境变量。见 [`export_desktop_proxy_env`]。
#[cfg(target_os = "linux")]
mod linux_desktop {
    use std::collections::HashMap;
    use std::process::Command;

    /// 桌面代理设置折算成的环境变量值。
    #[derive(Debug, PartialEq, Eq)]
    pub(super) struct DesktopProxy {
        pub http: Option<String>,
        pub https: Option<String>,
        /// 总带上本机地址：reqwest 不会自己绕开 localhost。
        pub no_proxy: String,
    }

    const PROXY_VARS: [&str; 6] = [
        "HTTP_PROXY",
        "http_proxy",
        "HTTPS_PROXY",
        "https_proxy",
        "ALL_PROXY",
        "all_proxy",
    ];

    fn env_set(key: &str) -> bool {
        std::env::var(key).is_ok_and(|v| !v.trim().is_empty())
    }

    pub(super) fn export() {
        // 用户自己设了代理变量就以它为准，同 `get_proxy_config` 的优先级。
        if PROXY_VARS.iter().any(|k| env_set(k)) {
            return;
        }
        let desktop = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default();
        if desktop.trim().is_empty() && std::env::var_os("DESKTOP_SESSION").is_none() {
            // 不在图形会话里（服务器、SSH），没有桌面设置可读。
            return;
        }
        // 同 Chromium：KDE 读 kioslaverc，其余桌面（GNOME、Cinnamon、Budgie 等）读 GSettings。
        let kde = desktop.split(':').any(|d| d.eq_ignore_ascii_case("KDE"));
        let (source, proxy) = if kde {
            ("KDE", read_kde())
        } else {
            ("GNOME", read_gnome())
        };
        let Some(proxy) = proxy else { return };
        if proxy.http.is_none() && proxy.https.is_none() {
            return;
        }
        for (keys, value) in [
            (["HTTP_PROXY", "http_proxy"], &proxy.http),
            (["HTTPS_PROXY", "https_proxy"], &proxy.https),
        ] {
            if let Some(value) = value {
                for key in keys {
                    std::env::set_var(key, value);
                }
            }
        }
        if !env_set("NO_PROXY") && !env_set("no_proxy") {
            for key in ["NO_PROXY", "no_proxy"] {
                std::env::set_var(key, &proxy.no_proxy);
            }
        }
        let _ = super::DESKTOP_PROXY_NOTE.set(format!(
            "{source}：http {}，https {}",
            proxy.http.as_deref().unwrap_or("直连"),
            proxy.https.as_deref().unwrap_or("直连"),
        ));
    }

    fn read_gnome() -> Option<DesktopProxy> {
        let output = Command::new("gsettings")
            .args(["list-recursively", "org.gnome.system.proxy"])
            .output()
            .ok()?;
        if !output.status.success() {
            return None;
        }
        gnome_from_listing(&String::from_utf8_lossy(&output.stdout))
    }

    fn read_kde() -> Option<DesktopProxy> {
        let text = std::fs::read_to_string(dirs::config_dir()?.join("kioslaverc")).ok()?;
        kde_from_kioslaverc(&text)
    }

    /// `gsettings list-recursively org.gnome.system.proxy` 的输出 → 代理；每行是「schema 键 值」。
    /// 只认 `mode` 为 `manual`。`use-same-proxy`（GNOME 设置界面不显示，缺省为真）为真且有 HTTP 代理时，
    /// HTTPS 也用它，同 Chromium。
    pub(super) fn gnome_from_listing(text: &str) -> Option<DesktopProxy> {
        let mut values: HashMap<String, &str> = HashMap::new();
        for line in text.lines() {
            let mut parts = line.splitn(3, ' ');
            let (Some(schema), Some(key), Some(value)) = (parts.next(), parts.next(), parts.next())
            else {
                continue;
            };
            let Some(sub) = schema.strip_prefix("org.gnome.system.proxy") else {
                continue;
            };
            let name = match sub.strip_prefix('.') {
                Some(sub) => format!("{sub}.{key}"),
                None => key.to_string(),
            };
            values.insert(name, value.trim());
        }
        if gvariant_strings(values.get("mode")?).first().map(String::as_str) != Some("manual") {
            return None;
        }
        let endpoint = |proto: &str| {
            let host = gvariant_strings(values.get(&format!("{proto}.host"))?)
                .into_iter()
                .next()?;
            // 整数可能带类型前缀（`int32 7890`），取最后一段。
            let port = values
                .get(&format!("{proto}.port"))?
                .split_whitespace()
                .last()?
                .parse::<u16>()
                .ok()?;
            proxy_url(&host, port)
        };
        let http = endpoint("http");
        let use_same = values.get("use-same-proxy").is_some_and(|v| *v == "true");
        let https = if use_same && http.is_some() {
            http.clone()
        } else {
            endpoint("https")
        };
        let ignore = values
            .get("ignore-hosts")
            .map(|v| gvariant_strings(v))
            .unwrap_or_default();
        Some(DesktopProxy {
            http,
            https,
            no_proxy: no_proxy_list(ignore),
        })
    }

    /// `kioslaverc` 的 `[Proxy Settings]` → 代理。只认 `ProxyType=1`（手动）；
    /// 地址写成 `http://主机:端口` 或 `http://主机 端口`（空格隔开）。
    pub(super) fn kde_from_kioslaverc(text: &str) -> Option<DesktopProxy> {
        let mut in_group = false;
        let mut values: HashMap<&str, &str> = HashMap::new();
        for line in text.lines() {
            let line = line.trim();
            if line.starts_with('[') {
                in_group = line.starts_with("[Proxy Settings]");
                continue;
            }
            if !in_group {
                continue;
            }
            let Some((key, value)) = line.split_once('=') else {
                continue;
            };
            // 去掉 KConfig 的修饰：`键[$e]`、`键[语言]`。
            let key = key.split('[').next().unwrap_or(key).trim();
            values.insert(key, value.trim());
        }
        if values.get("ProxyType").copied() != Some("1") {
            return None;
        }
        if values
            .get("ReversedException")
            .is_some_and(|v| v.eq_ignore_ascii_case("true"))
        {
            // 「只有列表里的主机走代理」没法用 NO_PROXY 表达，宁可直连也不把别的流量送进代理。
            return None;
        }
        let http = values.get("httpProxy").and_then(|v| kde_url(v));
        let https = values.get("httpsProxy").and_then(|v| kde_url(v));
        let ignore = values
            .get("NoProxyFor")
            .map(|v| v.split(',').map(str::to_string).collect())
            .unwrap_or_default();
        Some(DesktopProxy {
            http,
            https,
            no_proxy: no_proxy_list(ignore),
        })
    }

    fn kde_url(value: &str) -> Option<String> {
        let value = value.trim();
        if value.is_empty() || value.starts_with("socks") {
            return None;
        }
        let (host, port) = match value.rsplit_once(char::is_whitespace) {
            Some((host, port)) => (host.trim(), port.trim()),
            None => {
                let rest = value
                    .strip_prefix("http://")
                    .or_else(|| value.strip_prefix("https://"))
                    .unwrap_or(value)
                    .trim_end_matches('/');
                rest.rsplit_once(':')?
            }
        };
        proxy_url(host, port.parse::<u16>().ok()?)
    }

    /// 主机与端口 → `http://主机:端口`。HTTPS 请求也经 HTTP 协议连代理，由代理做 CONNECT 隧道。
    fn proxy_url(host: &str, port: u16) -> Option<String> {
        let host = host.trim();
        let host = host
            .strip_prefix("http://")
            .or_else(|| host.strip_prefix("https://"))
            .unwrap_or(host)
            .trim_end_matches('/');
        if host.is_empty() || port == 0 {
            return None;
        }
        if host.contains(':') && !host.starts_with('[') {
            Some(format!("http://[{host}]:{port}"))
        } else {
            Some(format!("http://{host}:{port}"))
        }
    }

    /// 直连列表 → `NO_PROXY`：`*.example.com` 换成 reqwest 认的 `.example.com`，本机地址总在里面。
    fn no_proxy_list(entries: Vec<String>) -> String {
        let mut list: Vec<String> = Vec::new();
        for entry in entries {
            let entry = entry.trim();
            let entry = match entry.strip_prefix("*.") {
                Some(rest) => format!(".{rest}"),
                None => entry.to_string(),
            };
            if !entry.is_empty() && !list.contains(&entry) {
                list.push(entry);
            }
        }
        for local in ["localhost", "127.0.0.1", "::1"] {
            if !list.iter().any(|e| e == local) {
                list.push(local.to_string());
            }
        }
        list.join(",")
    }

    /// GVariant 文本里的字符串（`'x'` 或数组 `['a', 'b']`，含单引号的串用双引号），按出现顺序。
    fn gvariant_strings(text: &str) -> Vec<String> {
        let mut out = Vec::new();
        let mut chars = text.chars();
        while let Some(c) = chars.next() {
            if c != '\'' && c != '"' {
                continue;
            }
            let mut s = String::new();
            while let Some(next) = chars.next() {
                match next {
                    '\\' => {
                        if let Some(escaped) = chars.next() {
                            s.push(escaped);
                        }
                    }
                    q if q == c => break,
                    other => s.push(other),
                }
            }
            out.push(s);
        }
        out
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        /// Ubuntu 22.04 上 GNOME 设置里填了手动代理后的实际输出。
        const GNOME_MANUAL: &str = "\
org.gnome.system.proxy autoconfig-url ''
org.gnome.system.proxy ignore-hosts ['localhost', '127.0.0.0/8', '::1']
org.gnome.system.proxy mode 'manual'
org.gnome.system.proxy use-same-proxy true
org.gnome.system.proxy.ftp host ''
org.gnome.system.proxy.ftp port 0
org.gnome.system.proxy.http authentication-password ''
org.gnome.system.proxy.http authentication-user ''
org.gnome.system.proxy.http enabled false
org.gnome.system.proxy.http host '192.168.122.1'
org.gnome.system.proxy.http port 7890
org.gnome.system.proxy.http use-authentication false
org.gnome.system.proxy.https host '192.168.122.1'
org.gnome.system.proxy.https port 7890
org.gnome.system.proxy.socks host ''
org.gnome.system.proxy.socks port 0
";

        #[test]
        fn gnome_manual_proxy() {
            assert_eq!(
                gnome_from_listing(GNOME_MANUAL),
                Some(DesktopProxy {
                    http: Some("http://192.168.122.1:7890".into()),
                    https: Some("http://192.168.122.1:7890".into()),
                    no_proxy: "localhost,127.0.0.0/8,::1,127.0.0.1".into(),
                })
            );
        }

        #[test]
        fn gnome_only_manual_mode_counts() {
            for mode in ["'none'", "'auto'"] {
                let text = GNOME_MANUAL.replace("mode 'manual'", &format!("mode {mode}"));
                assert_eq!(gnome_from_listing(&text), None, "{mode}");
            }
            assert_eq!(gnome_from_listing(""), None);
        }

        #[test]
        fn gnome_https_follows_use_same_proxy() {
            let only_http = GNOME_MANUAL
                .replace("https host '192.168.122.1'", "https host ''")
                .replace("https port 7890", "https port 0");
            let same = gnome_from_listing(&only_http).unwrap();
            assert_eq!(same.https.as_deref(), Some("http://192.168.122.1:7890"));

            let separate = only_http.replace("use-same-proxy true", "use-same-proxy false");
            assert_eq!(gnome_from_listing(&separate).unwrap().https, None);

            let other = GNOME_MANUAL
                .replace("use-same-proxy true", "use-same-proxy false")
                .replace("https host '192.168.122.1'", "https host 'proxy.lan'");
            assert_eq!(
                gnome_from_listing(&other).unwrap().https.as_deref(),
                Some("http://proxy.lan:7890")
            );
        }

        #[test]
        fn gnome_ignore_hosts_become_no_proxy() {
            // 含单引号的串 GVariant 写成双引号串。
            let text = GNOME_MANUAL.replace(
                "['localhost', '127.0.0.0/8', '::1']",
                "['*.example.com', \"it's\"]",
            );
            assert_eq!(
                gnome_from_listing(&text).unwrap().no_proxy,
                ".example.com,it's,localhost,127.0.0.1,::1"
            );
            let empty = GNOME_MANUAL.replace("['localhost', '127.0.0.0/8', '::1']", "@as []");
            assert_eq!(
                gnome_from_listing(&empty).unwrap().no_proxy,
                "localhost,127.0.0.1,::1"
            );
        }

        /// KDE Plasma 6 上「系统设置 → 网络 → 代理」填了手动代理后的 kioslaverc。
        const KDE_MANUAL: &str = "\
[$Version]
update_info=kioslave.upd:kioslave-cleanup
[Proxy Settings]
NoProxyFor=localhost,127.0.0.1,192.168.0.0/16,::1,*.kabegame.com
Proxy Config Script=http://127.0.0.1:33331/commands/pac
ProxyType=1
ftpProxy=http://192.168.1.16 7890
httpProxy=http://127.0.0.1:7890
httpsProxy=http://127.0.0.1 7891
socksProxy=socks://127.0.0.1:7890
[Other]
ProxyType=0
";

        #[test]
        fn kde_manual_proxy() {
            assert_eq!(
                kde_from_kioslaverc(KDE_MANUAL),
                Some(DesktopProxy {
                    http: Some("http://127.0.0.1:7890".into()),
                    https: Some("http://127.0.0.1:7891".into()),
                    no_proxy: "localhost,127.0.0.1,192.168.0.0/16,::1,.kabegame.com".into(),
                })
            );
        }

        #[test]
        fn kde_other_modes_are_ignored() {
            for kind in ["0", "2", "3", "4"] {
                let text = KDE_MANUAL.replace("ProxyType=1", &format!("ProxyType={kind}"));
                assert_eq!(kde_from_kioslaverc(&text), None, "ProxyType={kind}");
            }
            let reversed = KDE_MANUAL.replace("ProxyType=1", "ProxyType=1\nReversedException=true");
            assert_eq!(kde_from_kioslaverc(&reversed), None);
            assert_eq!(kde_from_kioslaverc(""), None);
        }

        #[test]
        fn kde_key_modifiers_and_ipv6() {
            let text = "[Proxy Settings]\nProxyType[$e]=1\nhttpProxy=http://[::1]:8080\n";
            let proxy = kde_from_kioslaverc(text).unwrap();
            assert_eq!(proxy.http.as_deref(), Some("http://[::1]:8080"));
            assert_eq!(proxy.https, None);
            assert_eq!(proxy.no_proxy, "localhost,127.0.0.1,::1");
        }
    }
}
