//! `plugin new`：从内嵌模板生成插件目录。

use super::args::NewPluginArgs;
use include_dir::{include_dir, Dir};
use kabegame_core::plugin as core_plugin;
use regex::Regex;
use std::collections::HashMap;
use std::path::Path;

const TEMPLATE_DIR: Dir<'_> = include_dir!("$CARGO_MANIFEST_DIR/src/cli/template");

/// 解析 cargo-generate.toml 的条件规则，返回忽略文件集（相对于仓库根）
fn parse_cargo_generate_conditions(
    toml_src: &str,
    backend_str: &str,
) -> Result<Vec<String>, String> {
    let mut ignored: Vec<String> = Vec::new();
    let mut current_condition: Option<String> = None;
    let mut in_conditional = false;

    for line in toml_src.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with("[conditional.") && trimmed.ends_with(']') {
            let cond = &trimmed[13..trimmed.len() - 1];
            let cond = cond.trim_matches('\'').trim_matches('"');
            current_condition = Some(cond.to_string());
            in_conditional = true;
            continue;
        }
        if in_conditional && (trimmed.starts_with('[') || trimmed.is_empty()) {
            in_conditional = false;
            current_condition = None;
            if trimmed.starts_with('[') && !trimmed.starts_with("[conditional.") {
                continue;
            }
        }
        if let Some(ref cond) = current_condition {
            if trimmed.starts_with("ignore") {
                let rest = trimmed.strip_prefix("ignore").unwrap_or("").trim();
                let rest = rest.strip_prefix('=').unwrap_or(rest).trim();
                let arr: Vec<String> = rest
                    .trim_start_matches('[')
                    .trim_end_matches(']')
                    .split(',')
                    .map(|s| s.trim().trim_matches('"').trim_matches('\'').to_string())
                    .filter(|s| !s.is_empty())
                    .collect();
                if eval_condition(cond, backend_str) {
                    ignored.extend(arr);
                }
            }
        }
    }
    Ok(ignored)
}

fn eval_condition(cond: &str, backend_str: &str) -> bool {
    if let Some(val) = cond.strip_prefix("backend != ").or_else(|| {
        cond.strip_prefix("backend != \"")
            .map(|s| s.trim_end_matches('"'))
    }) {
        let val = val.trim_matches('"');
        return backend_str != val;
    }
    if let Some(val) = cond.strip_prefix("backend == ").or_else(|| {
        cond.strip_prefix("backend == \"")
            .map(|s| s.trim_end_matches('"'))
    }) {
        let val = val.trim_matches('"');
        return backend_str == val;
    }
    false
}

/// 极简 Liquid 子集渲染：支持 {{ var }} 和 {% if var == "val" %} / {% elsif ... %} / {% else %} / {% endif %}
/// 一个够用的 liquid 子集：`{{ var }}` 与 `{% if/elsif/else/endif %}`，含 `{%- -%}` 空白控制。
///
/// 两个坑都踩过，别回退：
/// - 带 `-` 的空白控制标签要先剥掉 `-` 再认关键字。否则 `{%- if %}` 被当成未知标签整条跳过，
///   if / else 两个分支会一起写出去——生成过带重复 `main` 键的非法 package.json。
/// - 「当前该不该输出」看的是每层分支是否成立，不是「这层有没有分支命中过」；后者只用来决定
///   elsif / else 要不要接管。混用会让 `{% if %}A{% elsif %}B{% endif %}` 把 A、B 都写出去。
///
/// 不认识的标签 / 条件直接报错：模板写错时宁可 `plugin new` 失败，也不要静默生成坏文件。
fn render_liquid_template(
    template: &str,
    vars: &HashMap<String, String>,
) -> Result<String, String> {
    /// 一层 `{% if %}`：`parent_active` 是外层是否成立，`active` 是当前分支要不要输出，
    /// `taken` 记录本层是否已经有分支命中（elsif / else 据此短路）。
    struct Frame {
        parent_active: bool,
        active: bool,
        taken: bool,
    }

    let chars: Vec<char> = template.chars().collect();
    let len = chars.len();
    let mut out = String::with_capacity(template.len());
    let mut stack: Vec<Frame> = Vec::new();
    let mut i = 0;

    while i < len {
        let close = match (chars[i], chars.get(i + 1)) {
            ('{', Some('%')) => '%',
            ('{', Some('{')) => '}',
            _ => {
                if stack.iter().all(|f| f.active) {
                    out.push(chars[i]);
                }
                i += 1;
                continue;
            }
        };

        let end = find_tag_end(&chars, i + 2, close);
        let raw_body = chars_to_string(&chars[i + 2..end]);
        i = (end + 2).min(len);

        // 空白控制：`{%-` 吃掉前面已输出的空白，`-%}` 吃掉后面还没读的空白。
        if raw_body.starts_with('-') {
            while out.ends_with(|c: char| c.is_whitespace()) {
                out.pop();
            }
        }
        if raw_body.ends_with('-') {
            while i < len && chars[i].is_whitespace() {
                i += 1;
            }
        }
        let body = raw_body.trim_matches('-').trim();

        if close == '}' {
            if stack.iter().all(|f| f.active) {
                // 认不出的变量原样留着：模板里可能有并非变量的双花括号。
                out.push_str(
                    &vars
                        .get(body)
                        .cloned()
                        .unwrap_or_else(|| format!("{{{{ {body} }}}}")),
                );
            }
            continue;
        }

        if let Some(cond) = body.strip_prefix("if ") {
            let parent_active = stack.iter().all(|f| f.active);
            let hit = eval_liquid_cond(cond, vars)?;
            stack.push(Frame {
                parent_active,
                active: parent_active && hit,
                taken: hit,
            });
        } else if let Some(cond) = body.strip_prefix("elsif ") {
            let taken = stack
                .last()
                .ok_or_else(|| format!("模板里出现了没有 if 的 `{body}`"))?
                .taken;
            let hit = !taken && eval_liquid_cond(cond, vars)?;
            let frame = stack.last_mut().expect("checked above");
            frame.active = frame.parent_active && hit;
            frame.taken = taken || hit;
        } else if body == "else" {
            let frame = stack
                .last_mut()
                .ok_or_else(|| "模板里出现了没有 if 的 `else`".to_string())?;
            frame.active = frame.parent_active && !frame.taken;
            frame.taken = true;
        } else if body == "endif" {
            stack
                .pop()
                .ok_or_else(|| "模板里出现了没有 if 的 `endif`".to_string())?;
        } else {
            return Err(format!("模板里有不支持的标签 `{{% {body} %}}`"));
        }
    }

    if !stack.is_empty() {
        return Err("模板里有未闭合的 `{% if %}`".to_string());
    }

    Ok(out)
}

fn find_tag_end(chars: &[char], start: usize, tag_char: char) -> usize {
    let mut i = start;
    while i < chars.len() {
        if i + 1 < chars.len() && chars[i] == '%' && chars[i + 1] == '}' {
            return i;
        }
        if i + 1 < chars.len() && chars[i] == tag_char && chars[i + 1] == '}' {
            return i;
        }
        i += 1;
    }
    chars.len()
}

fn chars_to_string(chars: &[char]) -> String {
    chars.iter().collect()
}

/// 条件只支持 `<var> == "x"` / `<var> != "x"`，够模板用；其余报错而不是当成 false。
fn eval_liquid_cond(cond: &str, vars: &HashMap<String, String>) -> Result<bool, String> {
    let cond = cond.trim();
    for (op, want_eq) in [("==", true), ("!=", false)] {
        if let Some((lhs, rhs)) = cond.split_once(op) {
            let var = lhs.trim();
            let val = rhs.trim().trim_matches('"');
            let actual = vars
                .get(var)
                .ok_or_else(|| format!("模板条件 `{cond}` 引用了未知变量 `{var}`"))?;
            return Ok((actual == val) == want_eq);
        }
    }
    Err(format!("模板里有不支持的条件 `{cond}`"))
}

pub(super) fn new_plugin(args: NewPluginArgs) -> Result<(), String> {
    let plugin_id = core_plugin::plugin_id_from_package_name(&args.name);
    if !is_valid_plugin_name(plugin_id) {
        return Err(format!(
            "非法插件名 `{}`：只允许 kebab-case（如 `my-plugin`）",
            args.name
        ));
    }

    // 目录名 = package.json 的 name = `kabegame-plugin-<id>`；应用加载时剥离前缀得到 id
    let package_name = format!("{}{plugin_id}", core_plugin::PLUGIN_PACKAGE_PREFIX);
    let cwd = std::env::current_dir().map_err(|e| format!("读取当前目录失败: {e}"))?;
    let plugin_dir = cwd.join(&package_name);
    if plugin_dir.exists() {
        return Err(format!(
            "目标目录已存在，请先移除或更换名称: {}",
            plugin_dir.display()
        ));
    }

    std::fs::create_dir_all(&plugin_dir).map_err(|e| format!("创建插件目录失败: {e}"))?;

    let backend_str = args.backend.kb_backend_str().to_string();
    let backend_clone = backend_str.clone();
    let project_name = plugin_id.to_string();

    let cargo_gen_toml = TEMPLATE_DIR
        .get_file("cargo-generate.toml")
        .and_then(|f| f.contents_utf8())
        .unwrap_or("");
    let ignored = parse_cargo_generate_conditions(cargo_gen_toml, &backend_str)?;

    let mut vars = HashMap::new();
    vars.insert("project-name".to_string(), project_name.clone());
    vars.insert("backend".to_string(), backend_clone);
    // 模板里 @kabegame/plugin-sdk 与 @kabegame/types 的 npm 版本跟随 CLI 自身版本
    vars.insert(
        "kabegame-version".to_string(),
        env!("CARGO_PKG_VERSION").to_string(),
    );

    write_template_files(&TEMPLATE_DIR, &plugin_dir, &vars, &ignored)?;

    println!(
        "插件模板创建成功：{}（backend={}）",
        plugin_dir.display(),
        backend_str
    );
    Ok(())
}

/// 把内嵌模板目录递归写到 `out_dir`。
///
/// 注意 include_dir 的 `path()` 返回的是**相对模板根的完整路径**（`src/index.ts`），
/// 不是单层名字。曾经按「父目录前缀 + path()」拼接，于是写出了 `src/src/index.ts`、
/// `docs/docs/doc.md`——直接用 `path()` 即可。
fn write_template_files(
    dir: &Dir<'_>,
    out_dir: &Path,
    vars: &HashMap<String, String>,
    ignored: &[String],
) -> Result<(), String> {
    for entry in dir.entries() {
        let rel = entry.path().to_string_lossy().to_string();
        // cargo-generate.toml 只是模板自己的条件声明，不属于生成结果。
        if rel == "cargo-generate.toml" || is_ignored_template_path(&rel, ignored) {
            continue;
        }
        match entry {
            include_dir::DirEntry::Dir(sub_dir) => {
                write_template_files(sub_dir, out_dir, vars, ignored)?;
            }
            include_dir::DirEntry::File(file) => {
                let out_path = out_dir.join(&rel);
                if let Some(parent) = out_path.parent() {
                    std::fs::create_dir_all(parent)
                        .map_err(|e| format!("创建目录失败 {}: {e}", parent.display()))?;
                }
                let ext = out_path
                    .extension()
                    .and_then(|s| s.to_str())
                    .unwrap_or("")
                    .to_ascii_lowercase();
                let is_text = matches!(
                    ext.as_str(),
                    "json" | "js" | "ts" | "mjs" | "md" | "toml" | "gitignore"
                );

                match file.contents_utf8().filter(|_| is_text) {
                    Some(text) => {
                        let rendered = render_liquid_template(text, vars)?;
                        std::fs::write(&out_path, rendered)
                            .map_err(|e| format!("写入文件失败 {}: {e}", out_path.display()))?;
                    }
                    None => {
                        std::fs::write(&out_path, file.contents())
                            .map_err(|e| format!("写入文件失败 {}: {e}", out_path.display()))?;
                    }
                }
            }
        }
    }
    Ok(())
}

/// cargo-generate.toml 的 `ignore` 项既可以是文件也可以是目录，按路径段匹配：
/// `src` 命中 `src` 与 `src/index.ts`，但不命中 `srcfoo`。
fn is_ignored_template_path(rel: &str, ignored: &[String]) -> bool {
    ignored
        .iter()
        .any(|p| rel == p.as_str() || rel.starts_with(&format!("{p}/")))
}

fn is_valid_plugin_name(name: &str) -> bool {
    Regex::new(r"^[a-z][a-z0-9]*(-[a-z0-9]+)*$")
        .map(|re| re.is_match(name))
        .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    /// 模板 package.json 的 SDK / types 依赖必须是与 CLI 同版本的 npm 版本，不能是仓库内 file: 路径。
    #[test]
    fn test_template_package_json_uses_cli_version() {
        let mut vars = HashMap::new();
        vars.insert("project-name".to_string(), "my-plugin".to_string());
        vars.insert("backend".to_string(), "v8".to_string());
        vars.insert(
            "kabegame-version".to_string(),
            env!("CARGO_PKG_VERSION").to_string(),
        );

        let tmpl = TEMPLATE_DIR
            .get_file("package.json")
            .and_then(|f| f.contents_utf8())
            .unwrap();
        let rendered = render_liquid_template(tmpl, &vars).unwrap();
        let pkg: serde_json::Value = serde_json::from_str(&rendered).unwrap();
        let expected = format!("^{}", env!("CARGO_PKG_VERSION"));
        for dep in ["@kabegame/plugin-sdk", "@kabegame/types"] {
            assert_eq!(pkg["devDependencies"][dep], expected.as_str(), "{dep}");
        }
    }

    #[test]
    fn test_render_liquid_basic() {
        let mut vars = HashMap::new();
        vars.insert("project-name".to_string(), "my-plugin".to_string());
        vars.insert("backend".to_string(), "v8".to_string());

        let tmpl = r#"{"name": "{{ project-name }}", "backend": "{{ backend }}"}"#;
        let result = render_liquid_template(tmpl, &vars).unwrap();
        assert_eq!(result, r#"{"name": "my-plugin", "backend": "v8"}"#);
    }

    #[test]
    fn test_render_liquid_if_v8() {
        let mut vars = HashMap::new();
        vars.insert("backend".to_string(), "v8".to_string());

        let tmpl = "{% if backend == \"v8\" %}v8-block{% else %}other{% endif %}";
        let result = render_liquid_template(tmpl, &vars).unwrap();
        assert_eq!(result, "v8-block");
    }

    #[test]
    fn test_render_liquid_if_webview() {
        let mut vars = HashMap::new();
        vars.insert("backend".to_string(), "webview".to_string());

        let tmpl = "{% if backend == \"v8\" %}v8-block{% else %}web-block{% endif %}";
        let result = render_liquid_template(tmpl, &vars).unwrap();
        assert_eq!(result, "web-block");
    }

    /// elsif 只有第一个命中的分支该输出。曾经按「本层是否已命中」判断要不要输出，
    /// 导致 v8 分支和 webview 分支一起写出去（生成的 tsconfig.json 是两个拼起来的 JSON）。
    #[test]
    fn test_render_liquid_elsif_takes_only_first_match() {
        let mut vars = HashMap::new();
        vars.insert("backend".to_string(), "v8".to_string());

        let tmpl = "{% if backend == \"v8\" %}A{% elsif backend == \"webview\" %}B{% endif %}";
        assert_eq!(render_liquid_template(tmpl, &vars).unwrap(), "A");

        vars.insert("backend".to_string(), "webview".to_string());
        assert_eq!(render_liquid_template(tmpl, &vars).unwrap(), "B");
    }

    /// `{%- ... %}` / `{% ... -%}` 要被认成普通标签（只是多吃掉周围空白）。曾经因为
    /// `- if` 不匹配 `if ` 而把整条标签当未知内容跳过，if / else 两边都被写出去。
    #[test]
    fn test_render_liquid_whitespace_control() {
        let mut vars = HashMap::new();
        vars.insert("backend".to_string(), "v8".to_string());

        let tmpl = "head\n{%- if backend == \"v8\" %},v8{%- else %},web{%- endif %}\ntail";
        assert_eq!(
            render_liquid_template(tmpl, &vars).unwrap(),
            "head,v8\ntail"
        );

        let trim_after = "a{% if backend == \"v8\" -%}   \n  b{% endif %}";
        assert_eq!(render_liquid_template(trim_after, &vars).unwrap(), "ab");
    }

    #[test]
    fn test_render_liquid_rejects_broken_template() {
        let mut vars = HashMap::new();
        vars.insert("backend".to_string(), "v8".to_string());

        // 不认识的标签 / 条件 / 未闭合的 if 都要报错，不能静默生成坏文件。
        assert!(render_liquid_template("{% for x in y %}{% endfor %}", &vars).is_err());
        assert!(render_liquid_template("{% if nope %}x{% endif %}", &vars).is_err());
        assert!(render_liquid_template("{% if backend == \"v8\" %}x", &vars).is_err());
        assert!(render_liquid_template("{% endif %}", &vars).is_err());
    }

    /// 模板目录要按原样展开。include_dir 的 `path()` 已经是相对模板根的完整路径，
    /// 曾经再拼一层父前缀，写出了 `src/src/index.ts`、`docs/docs/doc.md`。
    fn render_template_to_temp(backend: &str) -> (PathBuf, Vec<String>) {
        let out_dir = std::env::temp_dir().join(format!(
            "kabegame-template-{backend}-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&out_dir);
        std::fs::create_dir_all(&out_dir).unwrap();

        let cargo_gen_toml = TEMPLATE_DIR
            .get_file("cargo-generate.toml")
            .and_then(|f| f.contents_utf8())
            .unwrap();
        let ignored = parse_cargo_generate_conditions(cargo_gen_toml, backend).unwrap();
        let mut vars = HashMap::new();
        vars.insert("project-name".to_string(), "my-plugin".to_string());
        vars.insert("backend".to_string(), backend.to_string());
        write_template_files(&TEMPLATE_DIR, &out_dir, &vars, &ignored).unwrap();

        let mut files = Vec::new();
        let mut stack = vec![out_dir.clone()];
        while let Some(dir) = stack.pop() {
            for entry in std::fs::read_dir(&dir).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    stack.push(path);
                } else {
                    files.push(
                        path.strip_prefix(&out_dir)
                            .unwrap()
                            .to_string_lossy()
                            .replace('\\', "/"),
                    );
                }
            }
        }
        files.sort();
        (out_dir, files)
    }

    #[test]
    fn test_write_template_files_v8_layout() {
        let (out_dir, files) = render_template_to_temp("v8");
        assert_eq!(
            files,
            vec![
                ".gitignore",
                "docs/doc.md",
                "icon.png",
                "package.json",
                "rspack.config.mjs",
                "src/i18n/en.json",
                "src/i18n/index.ts",
                "src/i18n/ja.json",
                "src/i18n/ko.json",
                "src/i18n/zh.json",
                "src/i18n/zhtw.json",
                "src/index.ts",
                "tsconfig.json",
            ]
        );
        for name in ["package.json", "tsconfig.json"] {
            let raw = std::fs::read_to_string(out_dir.join(name)).unwrap();
            let json: serde_json::Value = serde_json::from_str(&raw)
                .unwrap_or_else(|e| panic!("生成的 {name} 不是合法 JSON: {e}\n{raw}"));
            if name == "package.json" {
                assert_eq!(json["name"], "kabegame-plugin-my-plugin");
                assert_eq!(json["kbBackend"], "v8");
                assert_eq!(json["main"], "dist/main.js");
            }
        }
        std::fs::remove_dir_all(&out_dir).unwrap();
    }

    #[test]
    fn test_write_template_files_webview_layout() {
        let (out_dir, files) = render_template_to_temp("webview");
        assert_eq!(
            files,
            vec![
                ".gitignore",
                "crawl.js",
                "docs/doc.md",
                "icon.png",
                "package.json",
                "tsconfig.json",
            ]
        );
        let pkg: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(out_dir.join("package.json")).unwrap())
                .unwrap();
        assert_eq!(pkg["kbBackend"], "webview");
        assert_eq!(pkg["main"], "crawl.js");
        let ts = std::fs::read_to_string(out_dir.join("tsconfig.json")).unwrap();
        let ts: serde_json::Value = serde_json::from_str(&ts).unwrap();
        assert_eq!(ts["include"][0], "crawl.js");
        std::fs::remove_dir_all(&out_dir).unwrap();
    }

    #[test]
    fn test_parse_cargo_generate_conditions() {
        let toml = r#"
[placeholders]
backend = { type = "string", choices = ["v8", "webview"] }

[conditional.'backend != "v8"']
ignore = ["src", "rspack.config.mjs"]

[conditional.'backend == "webview"']
ignore = ["tsconfig.json"]
"#;
        let ignored = parse_cargo_generate_conditions(toml, "v8").unwrap();
        // v8 -> "backend != v8" is false, so src/rspack not ignored;
        // "backend == webview" is false.
        assert!(!ignored.contains(&"src".to_string()));
        assert!(!ignored.contains(&"rspack.config.mjs".to_string()));

        let ignored_webview = parse_cargo_generate_conditions(toml, "webview").unwrap();
        assert!(ignored_webview.contains(&"src".to_string()));
        assert!(ignored_webview.contains(&"rspack.config.mjs".to_string()));
        assert!(ignored_webview.contains(&"tsconfig.json".to_string()));
    }
}
