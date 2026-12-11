//! Game assets the builder generates with fal.ai: `assets_image_generate` (a picture: a texture, a sky,
//! concept art) and `assets_model_generate` (a low-poly GLB model, from a description or a picture). Each one
//! is paid for, so a project has a budget: the builder spends freely under it, and the person is
//! asked before it goes over. Nothing is generated unless the person turned it on for the project
//! (`project_assets_allow`). Every asset and its cost is listed in the project (assets.json).
//! The provider comes from the `AssetProviders` registry and the models and prices from the
//! asset table, so the cost is known before anything is spent.

use crate::inbox::Inbox;
use crate::tool::{Ctx, Effects, Requires, ToolOutput, ToolSpec, Toolset, parse_params, schema_of};
use crate::tools::interaction_tools::{Verdict, ask_approval, inbox, inside, resolve, workspace_of};
use crate::workspace::{AssetRecord, OWN_NAMES, Workspace, real_path, really_inside};
use craft_anything_engines::assets::{AssetProvider, AssetProviders, AssetRequest, Catalogue, Generated, Shape, about_usd, fal, usd};
use craft_anything_evidence::{ErrorCode, ToolError};
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

/// The person's key for each asset provider (by provider id), put in the session by the tool
/// server or a build's run (read from the keychain; a key never travels on a command line or into a
/// log).
#[derive(Default)]
pub struct AssetKeys(pub std::collections::BTreeMap<String, String>);

impl AssetKeys {
    /// The key for `provider`, if one is set up.
    pub fn get(&self, provider: &str) -> Option<&str> {
        self.0.get(provider).map(String::as_str).filter(|k| !k.trim().is_empty())
    }
}

/// Remembered when the person says "always" to going over the budget.
const OVER_BUDGET: &str = "assets:over-budget";

pub fn specs() -> Vec<ToolSpec> {
    let effects = Effects::ACCESSES_NETWORK.union(Effects::WRITES_FILESYSTEM);
    vec![
        ToolSpec {
            id: "assets_image_generate",
            title: "Generate a picture",
            summary: &summaries().0,
            beginner: "Makes a picture for your game, like a texture or a sky.",
            toolset: Toolset::Core,
            effects,
            requires: Requires::Nothing,
            input_schema: schema_of::<ImageParams>,
            run: assets_image_generate,
        },
        ToolSpec {
            id: "assets_model_generate",
            title: "Generate a 3D model",
            summary: &summaries().1,
            beginner: "Makes a 3D object for your game, like a crate, a tree or a car.",
            toolset: Toolset::Core,
            effects,
            requires: Requires::Nothing,
            input_schema: schema_of::<ModelParams>,
            run: assets_model_generate,
        },
    ]
}

/// The two tools' summaries, with the prices and face limits of the asset table's default models.
fn summaries() -> &'static (String, String) {
    static TEXT: OnceLock<(String, String)> = OnceLock::new();
    TEXT.get_or_init(|| {
        let c = Catalogue::built_in();
        let (picture, picture_model) = c.image_model(None).map(|m| (m.cost(Shape::Square), m.name.as_str())).unwrap_or((0.0, "the default model"));
        let (textured, faces) = c.model_3d(None).map(|m| (m.cost(true), m.faces())).unwrap_or((0.0, 48..=20_000));
        let image = format!(
            "Make a picture with fal.ai ({picture_model}) and save it as a PNG inside app/: a texture, a sky or background, an icon, a title screen or concept art. shape: square (1024x1024, default), wide (1024x576) or tall (576x1024). Costs {}, counted against the project's asset budget. Describe original designs in the original's style; never ask for recognisable characters, logos or brand artwork. Returns where it was saved, the cost and the budget left.",
            about_usd(picture)
        );
        let model = format!(
            "Make a game-ready, low-poly 3D model (GLB) with fal.ai (Tripo P1) and save it inside app/. Give a prompt (a picture is made first, then turned into the model) or an image (a web address, or a picture inside the project such as reference/picture-1.png). faces caps the face count ({} to {}, default {DEFAULT_FACES}): about 500-1500 for small props and pickups, 2000-5000 for weapons, furniture and vehicles, 6000-15000 for main characters; fewer faces run faster, so use the fewest that still look right. textured (default true) gives colours and surfaces. A textured model costs {} plus {} for the picture, counted against the project's asset budget; it takes a minute or two. Describe one original object per model; never ask for recognisable characters, logos or brand artwork. Returns where it was saved, the cost and the budget left.",
            faces.start(),
            faces.end(),
            usd(textured),
            usd(picture)
        );
        (image, model)
    })
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ImageParams {
    /// What to draw, in detail (subject, style, colours, lighting).
    pub prompt: String,
    /// Where to save it, relative to app/, ending in .png (e.g. Assets/Textures/crate.png).
    pub save_as: String,
    /// square (default), wide or tall.
    #[serde(default)]
    pub shape: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ModelParams {
    /// Where to save it, relative to app/, ending in .glb (e.g. Assets/Models/crate.glb).
    pub save_as: String,
    /// What to make: one object, described in detail. Used when no image is given.
    #[serde(default)]
    pub prompt: String,
    /// A picture to turn into the model: a web address, or a picture inside the project.
    #[serde(default)]
    pub image: String,
    /// Colours and surfaces (default true); false makes a plain grey model for $0.40 instead of $0.50.
    #[serde(default)]
    pub textured: Option<bool>,
    /// Most faces the model may have, 48 to 20000 (default 3000). Fewer faces run faster.
    #[serde(default)]
    pub faces: Option<u32>,
}

/// A mid-sized game prop: detailed enough up close, cheap to draw many of.
const DEFAULT_FACES: u32 = 3000;

/// What a generation needs: the keys, the providers, the inbox (for the over-budget question) and
/// the project.
struct Job {
    keys: std::sync::Arc<AssetKeys>,
    providers: AssetProviders,
    inbox: Inbox,
    ws: Workspace,
}

fn job(ctx: &Ctx<'_>) -> Result<Job, ToolError> {
    // First: outside a project no keys are loaded, so "no key" would be wrong for a saved one (#923).
    let not_project = || ToolError::new(ErrorCode::FeatureMissing, "Assets can only be generated inside a Craft Anything project.");
    let inbox = inbox(ctx).ok_or_else(not_project)?;
    let ws = workspace_of(&inbox).ok_or_else(not_project)?;
    let keys = ctx.session.ext.get::<AssetKeys>().unwrap_or_default();
    // A session can bring its own providers (a fork, a test); otherwise the built-in ones.
    let providers = ctx.session.ext.get::<AssetProviders>().map(|p| p.as_ref().clone()).unwrap_or_default();
    if !providers.ids().iter().any(|id| keys.get(id).is_some()) {
        return Err(no_key("fal.ai"));
    }
    if !ws.manifest.generate_assets {
        return Err(ToolError::new(ErrorCode::NoPermission, "The person hasn't turned on generated assets for this project.").with_remediation(
            "Make these assets with simple shapes and colours instead, and tell the person they can turn on generated assets for this game in the app.",
        ));
    }
    Ok(Job { keys, providers, inbox, ws })
}

fn no_key(provider: &str) -> ToolError {
    ToolError::new(ErrorCode::BadSettings, format!("No {provider} key is set up, so pictures and 3D models can't be generated.")).with_remediation(format!(
        "Make these assets with simple shapes and colours instead, and tell the person they can add a {provider} key in Settings → AI for realistic ones."
    ))
}

impl Job {
    /// The key for `provider`, checked before anything is asked or spent.
    fn key(&self, provider: &dyn AssetProvider) -> Result<String, ToolError> {
        self.keys.get(provider.id()).map(str::to_string).ok_or_else(|| no_key(provider.name()))
    }
}

/// Where to save inside app/: (full path, path relative to app/). `ext` is the required extension.
fn save_path(ws: &Workspace, save_as: &str, ext: &str) -> Result<(PathBuf, String), ToolError> {
    let app = ws.app_dir();
    // Only user input accepts an app/ hint; resolved paths are never parsed as hints again.
    let rel = save_as.trim().trim_start_matches("./").trim_start_matches("app/").trim_start_matches("app\\");
    let path = resolve(&app, rel).ok_or_else(|| ToolError::invalid("save_as must be a file path inside app/"))?;
    validate_asset_path(ws, &path, ext)?;
    let shown = path.strip_prefix(&app).unwrap_or(&path).display().to_string();
    #[cfg(windows)]
    let shown = shown.replace('\\', "/");
    Ok((path, shown))
}

/// Recheck the resolved destination, preserving its identity across a slow provider call.
fn validate_asset_path(ws: &Workspace, path: &Path, ext: &str) -> Result<(), ToolError> {
    let app = ws.app_dir();
    if !inside(&app, path) || path == app {
        return Err(ToolError::invalid("save_as must be a file path inside app/"));
    }
    let short_name = |part: &str| part.split('~').skip(1).any(|after| after.starts_with(|c: char| c.is_ascii_digit()));
    let mut parts = path.strip_prefix(&app).unwrap_or(path).components();
    if parts.any(|component| {
        let part = component.as_os_str().to_string_lossy();
        part.ends_with(['.', ' ']) || part.contains(':') || short_name(&part)
    }) {
        return Err(ToolError::invalid(
            "save_as must use plain names: no part may end in a dot or space, contain ':' or look like a short name such as NAME~1",
        ));
    }
    if !really_inside(&app, path) || !really_inside(&ws.root, &app) {
        return Err(ToolError::invalid("save_as leads outside app/ through a link; save it somewhere else inside app/"));
    }
    if is_record(ws, path) {
        return Err(ToolError::invalid("save_as must not be one of Craft Anything's own records; save it in a folder of the app such as Assets/"));
    }
    if path.is_dir() {
        return Err(ToolError::invalid(format!("save_as names a folder; give a file path inside it ending in .{ext}")));
    }
    if !path.extension().is_some_and(|ending| ending.eq_ignore_ascii_case(ext)) {
        return Err(ToolError::invalid(format!("save_as must end in .{ext}")));
    }
    for parent in path.ancestors().skip(1).take_while(|parent| inside(&app, parent)) {
        match std::fs::metadata(parent) {
            Ok(metadata) if !metadata.is_dir() => return Err(ToolError::invalid("A parent of save_as is a file, not a folder.")),
            Ok(_) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(ToolError::io(parent.display(), error)),
        }
    }
    Ok(())
}

fn is_record(ws: &Workspace, path: &Path) -> bool {
    // Equal by lower- or upper-case mapping, so "Reference" and "attachmentſ" meet their records too.
    let same = |a: &str, b: &str| a.to_lowercase() == b.to_lowercase() || a.to_uppercase() == b.to_uppercase();
    let named = |root: &Path, p: &Path| {
        p.strip_prefix(root).ok().and_then(|r| r.components().next()).is_some_and(|first| {
            let first = first.as_os_str().to_string_lossy();
            OWN_NAMES.iter().any(|n| same(n, &first))
        })
    };
    // Asset writes also reserve checks/ in an in-place project: it holds verification evidence.
    ws.is_own_record(path) || named(&ws.root, path) || matches!((real_path(&ws.root), real_path(path)), (Some(root), Some(p)) if named(&root, &p))
}

/// Go ahead if this stays within the budget, else ask the person (unless they said "always").
fn within_budget(ctx: &mut Ctx<'_>, inbox: &Inbox, ws: &mut Workspace, cost: f64) -> Result<(), ToolError> {
    let spent = ws.assets_spent();
    let budget = ws.manifest.asset_budget_usd;
    if spent + cost <= budget + 1e-9 || ws.manifest.allowed_actions.iter().any(|k| k == OVER_BUDGET) {
        return Ok(());
    }
    // Auto mode doesn't stop to ask, and doesn't spend the person's money past the budget unasked.
    if ctx.session.settings.auto_mode {
        return Err(ToolError::new(ErrorCode::OverLimit, format!("This project's ${budget:.2} asset budget is used up (${spent:.2} so far)."))
            .with_remediation("Use simple shapes, colours and the assets already made for the rest. The person can raise the budget in the app."));
    }
    let title = format!("Spend about ${cost:.2} more on game pictures and 3D models?");
    let detail = format!(
        "This project's ${budget:.2} budget for generated assets is used up (${spent:.2} so far). Allow once for this asset, or always to let the builder keep generating for this project."
    );
    match ask_approval(ctx, inbox, Some(ws), &title, &detail, OVER_BUDGET)? {
        Verdict::Yes => Ok(()),
        Verdict::No(_) | Verdict::NoAnswer => Err(ToolError::new(ErrorCode::OverLimit, "The asset budget is used up and the person didn't raise it.")
            .with_remediation("Use simple shapes, colours and the assets already made for the rest.")),
    }
}

/// Save a generated file and list it with its cost.
fn keep(ws: &Workspace, path: &Path, rel: &str, kind: &str, made_from: &str, g: &Generated) -> Result<(), ToolError> {
    // Generation can take minutes: validate again before writing, not only before paying.
    let extension = path.extension().and_then(|ext| ext.to_str()).ok_or_else(|| ToolError::invalid("The generated asset has no file extension."))?;
    validate_asset_path(ws, path, extension)?;
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| ToolError::io(parent.display(), e))?;
    }
    crate::project::write_atomic(path, &g.bytes)?;
    ws.record_asset(AssetRecord {
        file: rel.to_string(),
        kind: kind.into(),
        prompt: made_from.chars().take(1000).collect(),
        cost_usd: g.cost_usd,
        at_ms: crate::inbox::now_ms(),
    })
}

fn summary(ws: &Workspace, saved: &str, cost: f64, extra: Value) -> ToolOutput {
    let spent = ws.assets_spent();
    let mut v =
        json!({"saved": saved, "cost_usd": round(cost), "spent_usd": round(spent), "budget_left_usd": round((ws.manifest.asset_budget_usd - spent).max(0.0))});
    if let (Some(o), Some(e)) = (v.as_object_mut(), extra.as_object()) {
        o.extend(e.clone());
    }
    ToolOutput::Value(v)
}

fn round(x: f64) -> f64 {
    (x * 100.0).round() / 100.0
}

fn prompt_ok(p: &str) -> Result<&str, ToolError> {
    let p = p.trim();
    if p.is_empty() || p.len() > 2000 {
        return Err(ToolError::invalid("prompt must be 1..=2000 characters"));
    }
    Ok(p)
}

fn assets_image_generate(ctx: &mut Ctx<'_>, params: Value) -> Result<ToolOutput, ToolError> {
    let p: ImageParams = parse_params(params)?;
    let prompt = prompt_ok(&p.prompt)?;
    let shape = match p.shape.as_deref() {
        None => Shape::Square,
        Some(s) => Shape::parse(s).ok_or_else(|| ToolError::invalid("shape must be square, wide or tall"))?,
    };
    let mut j = job(ctx)?;
    let (path, rel) = save_path(&j.ws, &p.save_as, "png")?;
    let model = Catalogue::built_in().image_model(ctx.session.settings.assets.image_model.as_deref())?;
    let req = AssetRequest::Image { model, prompt, shape };
    let provider = j.providers.for_request(&req)?;
    let key = j.key(provider.as_ref())?;
    within_budget(ctx, &j.inbox, &mut j.ws, provider.estimate(&req)?)?;
    ctx.report(None, "Making a picture…");
    let g = provider.generate(&key, &req)?;
    keep(&j.ws, &path, &rel, "image", prompt, &g)?;
    Ok(summary(&j.ws, &rel, g.cost_usd, json!({})))
}

fn assets_model_generate(ctx: &mut Ctx<'_>, params: Value) -> Result<ToolOutput, ToolError> {
    let p: ModelParams = parse_params(params)?;
    let textured = p.textured.unwrap_or(true);
    let faces = p.faces.unwrap_or(DEFAULT_FACES);
    let catalogue = Catalogue::built_in();
    let model = catalogue.model_3d(None)?;
    let range = model.faces();
    if !range.contains(&faces) {
        return Err(ToolError::invalid(format!("faces must be {} to {}", range.start(), range.end())));
    }
    let mut j = job(ctx)?;
    let (path, rel) = save_path(&j.ws, &p.save_as, "glb")?;
    let image = p.image.trim();
    let from_prompt = image.is_empty();
    // The picture's address isn't known yet; the estimate doesn't depend on it.
    let model_req = AssetRequest::Model3d { model, image_url: "", textured, faces };
    let provider = j.providers.for_request(&model_req)?;
    let key = j.key(provider.as_ref())?;
    let mut estimate = provider.estimate(&model_req)?;
    // From a prompt, a picture is made first: with the picture model chosen in Settings.
    let mut picture_maker = None;
    if from_prompt {
        let image_model = catalogue.image_model(ctx.session.settings.assets.image_model.as_deref())?;
        let picture_req = AssetRequest::Image { model: image_model, prompt: &p.prompt, shape: Shape::Square };
        let picture_provider = j.providers.for_request(&picture_req)?;
        let picture_key = j.key(picture_provider.as_ref())?;
        estimate += picture_provider.estimate(&picture_req)?;
        picture_maker = Some((image_model, picture_provider, picture_key));
    }
    let source = if from_prompt { None } else { Some(image_source(&j.ws, image)?) };
    let picture_place = if from_prompt {
        let picture_path = path.with_extension("png");
        validate_asset_path(&j.ws, &picture_path, "png")?;
        let picture_relative = picture_path.strip_prefix(j.ws.app_dir()).map_err(|_| ToolError::internal("the picture is outside app/"))?.display().to_string();
        #[cfg(windows)]
        let picture_relative = picture_relative.replace('\\', "/");
        Some((picture_path, picture_relative))
    } else {
        None
    };
    within_budget(ctx, &j.inbox, &mut j.ws, estimate)?;
    let mut cost = 0.0;
    let mut picture = Value::Null;
    let (url, made_from) = match source {
        Some(src) => (src, format!("from {image}")),
        None => {
            let prompt = prompt_ok(&p.prompt).map_err(|_| ToolError::invalid("give a prompt (what to make) or an image to make it from"))?;
            let (image_model, picture_provider, picture_key) = picture_maker.ok_or_else(|| ToolError::internal("no picture model was chosen"))?;
            ctx.report(None, "Making a picture of it first…");
            // Image-to-3D works best from one whole object on a plain background.
            let described = format!(
                "{prompt}. One whole object, centred and fully in view, on a plain light-grey background, soft even lighting, three-quarter view, no text."
            );
            let g = picture_provider.generate(&picture_key, &AssetRequest::Image { model: image_model, prompt: &described, shape: Shape::Square })?;
            let (pic_path, pic_rel) = picture_place.ok_or_else(|| ToolError::internal("no place was chosen for the picture"))?;
            keep(&j.ws, &pic_path, &pic_rel, "image", prompt, &g)?;
            cost += g.cost_usd;
            picture = Value::String(pic_rel);
            (g.url, prompt.to_string())
        }
    };
    ctx.report(None, "Turning it into a 3D model (a minute or two)…");
    let g = provider.generate(&key, &AssetRequest::Model3d { model, image_url: &url, textured, faces })?;
    keep(&j.ws, &path, &rel, "model", &made_from, &g)?;
    cost += g.cost_usd;
    Ok(summary(&j.ws, &rel, cost, json!({"picture": picture, "textured": textured, "faces": faces})))
}

/// The picture a model is made from: a web address as it is, or a picture in the project sent
/// inline.
fn image_source(ws: &Workspace, image: &str) -> Result<String, ToolError> {
    if image.starts_with("https://") || image.starts_with("http://") {
        return Ok(image.to_string());
    }
    let path = resolve(&ws.root, image)
        .filter(|p| inside(&ws.root, p) && really_inside(&ws.root, p))
        .ok_or_else(|| ToolError::invalid("image must be a web address or a picture inside the project"))?;
    let media = match path.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase).as_deref() {
        Some("png") => "image/png",
        Some("jpg" | "jpeg") => "image/jpeg",
        Some("webp") => "image/webp",
        _ => return Err(ToolError::invalid("image must be a PNG, JPEG or WebP picture")),
    };
    let meta = std::fs::metadata(&path).map_err(|e| ToolError::io(path.display(), e))?;
    if meta.len() > 20 << 20 {
        return Err(ToolError::invalid("that picture is over 20 MB"));
    }
    let bytes = std::fs::read(&path).map_err(|e| ToolError::io(path.display(), e))?;
    Ok(fal::data_uri(&bytes, media))
}

#[cfg(test)]
mod tests {
    #[test]
    fn review_saving_uses_the_resolved_destination_not_the_display_hint() {
        let (_dir, w) = ws();
        std::fs::create_dir_all(w.app_dir().join("app")).unwrap();
        let parent = w.app_dir().join("logo.png");
        let nested = w.app_dir().join("app/logo.png");
        std::fs::write(&parent, b"parent image").unwrap();
        std::fs::write(&nested, b"nested image").unwrap();
        let (path, relative) = save_path(&w, "Assets/../app/logo.png", "png").unwrap();
        assert_eq!(path, nested);
        let generated = Generated { url: "https://stand-in/image.png".into(), bytes: b"new nested image".to_vec(), cost_usd: 0.1 };
        keep(&w, &path, &relative, "image", "test", &generated).unwrap();
        assert_eq!(std::fs::read(nested).unwrap(), b"new nested image");
        assert_eq!(std::fs::read(parent).unwrap(), b"parent image");
    }

    #[test]
    fn review_a_file_as_output_parent_is_rejected_before_provider_billing() {
        let (_dir, w) = ws();
        std::fs::create_dir_all(w.app_dir()).unwrap();
        std::fs::write(w.app_dir().join("Assets"), b"an app file").unwrap();
        let stand_in = std::sync::Arc::new(StandIn::default());
        let mut providers = AssetProviders::built_in();
        providers.register(stand_in.clone());
        let mut session = crate::testing::session();
        session.settings.assets.image_model = Some("flux-schnell".into());
        let engine = crate::Engine::new(session);
        {
            let mut session = engine.session();
            session.ext.insert(std::sync::Arc::new(InboxDir(w.inbox_dir())));
            session.ext.insert(std::sync::Arc::new(AssetKeys([("fal".into(), "k-1".into())].into())));
            session.ext.insert(std::sync::Arc::new(providers));
        }
        assert!(
            engine.call("assets_image_generate", json!({"prompt":"a sky","save_as":"Assets/icon.png"}), crate::CallOptions::new(crate::Caller::Mcp)).is_err()
        );
        assert!(stand_in.0.lock().unwrap().is_empty(), "a provider was called despite an impossible parent folder");
        assert_eq!(std::fs::read(w.app_dir().join("Assets")).unwrap(), b"an app file");
    }

    #[cfg(unix)]
    #[test]
    fn review_unix_backslashes_remain_part_of_the_resolved_file_name() {
        let (_dir, w) = ws();
        std::fs::create_dir_all(w.app_dir().join("Assets")).unwrap();
        let parent = w.app_dir().join("Assets/logo.png");
        std::fs::write(&parent, b"unchanged").unwrap();
        let (path, relative) = save_path(&w, r"Assets\logo.png", "png").unwrap();
        assert_eq!(relative, r"Assets\logo.png");
        let generated = Generated { url: "https://stand-in/image.png".into(), bytes: b"literal name".to_vec(), cost_usd: 0.1 };
        keep(&w, &path, &relative, "image", "test", &generated).unwrap();
        assert_eq!(std::fs::read(path).unwrap(), b"literal name");
        assert_eq!(std::fs::read(parent).unwrap(), b"unchanged");
    }

    #[cfg(any(windows, unix))]
    fn directory_link(source: &Path, link: &Path) {
        #[cfg(unix)]
        std::os::unix::fs::symlink(source, link).unwrap();
        #[cfg(windows)]
        {
            let out = craft_anything_platform::Process::new("cmd.exe")
                .args(["/D", "/C", "mklink", "/J"])
                .arg(link)
                .arg(source)
                .timeout(Duration::from_secs(10))
                .run()
                .unwrap();
            assert!(out.success, "{out:?}");
        }
    }

    #[cfg(any(windows, unix))]
    #[test]
    fn boundary_linked_apps_outputs_and_image_sources_are_refused() {
        let (_dir, w) = ws();
        let outside = tempfile::tempdir().unwrap();
        std::fs::write(outside.path().join("source.png"), b"outside").unwrap();
        directory_link(outside.path(), &w.app_dir());
        assert!(save_path(&w, "x.png", "png").is_err());
        assert!(image_source(&w, "app/source.png").is_err());
        #[cfg(unix)]
        std::fs::remove_file(w.app_dir()).unwrap();
        #[cfg(windows)]
        std::fs::remove_dir(w.app_dir()).unwrap();
        std::fs::create_dir(w.app_dir()).unwrap();
        directory_link(outside.path(), &w.app_dir().join("out"));
        assert!(save_path(&w, "out/x.png", "png").is_err());
        assert!(image_source(&w, "app/out/source.png").is_err());
        assert!(!outside.path().join("x.png").exists());
    }

    #[cfg(any(windows, unix))]
    #[test]
    fn boundary_an_output_link_changed_during_generation_is_rechecked() {
        let (_dir, w) = ws();
        std::fs::create_dir_all(w.app_dir().join("Assets")).unwrap();
        let (path, relative) = save_path(&w, "Assets/x.png", "png").unwrap();
        let outside = tempfile::tempdir().unwrap();
        std::fs::rename(w.app_dir().join("Assets"), w.app_dir().join("earlier-assets")).unwrap();
        directory_link(outside.path(), &w.app_dir().join("Assets"));
        let generated = Generated { url: "https://stand-in/picture.png".into(), bytes: b"image".to_vec(), cost_usd: 0.1 };
        assert!(keep(&w, &path, &relative, "image", "test", &generated).is_err(), "the output escaped after preflight");
        assert!(!outside.path().join("x.png").exists());
        assert!(w.assets().is_empty());
    }

    #[test]
    fn boundary_invalid_intermediate_picture_paths_never_call_a_provider() {
        let (_dir, w) = ws();
        std::fs::create_dir_all(w.app_dir().join("Assets/crate.png")).unwrap();
        let stand_in = std::sync::Arc::new(StandIn::default());
        let mut providers = AssetProviders::built_in();
        providers.register(stand_in.clone());
        let mut session = crate::testing::session();
        session.settings.assets.image_model = Some("flux-schnell".into());
        let engine = crate::Engine::new(session);
        {
            let mut session = engine.session();
            session.ext.insert(std::sync::Arc::new(InboxDir(w.inbox_dir())));
            session.ext.insert(std::sync::Arc::new(AssetKeys([("fal".into(), "k-1".into())].into())));
            session.ext.insert(std::sync::Arc::new(providers));
        }
        assert!(
            engine
                .call("assets_model_generate", json!({"prompt":"a crate","save_as":"Assets/crate.glb"}), crate::CallOptions::new(crate::Caller::Mcp))
                .is_err()
        );
        assert!(stand_in.0.lock().unwrap().is_empty(), "a provider was called before validating the picture destination");
        assert!(w.assets().is_empty());
    }

    #[test]
    fn asset_outputs_refuse_aliases_folders_and_native_planning_records() {
        let (_dir, ws) = ws();
        for path in ["Assets./x.png", "Assets /x.png", "x.png:hidden.png", "REFERE~1/x.png"] {
            assert!(save_path(&ws, path, "png").is_err(), "{path}");
        }
        std::fs::create_dir_all(ws.app_dir().join("Assets/folder.png")).unwrap();
        assert!(save_path(&ws, "Assets/folder.png", "png").is_err());
        assert!(save_path(&ws, "Assets/new/v1.2/sky~a.png", "png").is_ok());
        assert!(save_path(&ws, "checks/own/icon.png", "png").is_ok());
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("index.html"), "<p>Hi</p>").unwrap();
        let in_place = Workspace::create_at(dir.path(), "Site", "x", TargetRef::None, Some(crate::workspace::ExistingFiles::Edit)).unwrap();
        let state = in_place.investigation_dir().join("extensions/planning/state.json");
        std::fs::create_dir_all(state.parent().unwrap()).unwrap();
        std::fs::write(&state, b"kept planning state").unwrap();
        for path in [
            "Reference/x.png",
            "attachmentſ/x.png",
            "investigation.cany/extensions/planning/state.json",
            "INVESTIGATION.CANY/extensions/planning/plan.png",
            "inbox/x.png",
            "checks/round-1/screenshot.png",
        ] {
            let ext = if path.ends_with(".json") { "json" } else { "png" };
            assert!(save_path(&in_place, path, ext).is_err(), "{path}");
        }
        assert_eq!(std::fs::read(state).unwrap(), b"kept planning state");
        assert!(save_path(&in_place, "images/new.png", "png").is_ok());
    }

    use super::*;
    use crate::inbox::{Answer, InboxDir};
    use crate::workspace::TargetRef;
    use std::time::Duration;

    /// A game whose person allows generated assets.
    fn ws() -> (tempfile::TempDir, Workspace) {
        let dir = tempfile::tempdir().unwrap();
        let mut w = Workspace::create(dir.path(), "game", "A snake game", TargetRef::None).unwrap();
        w.set_person(|m| m.generate_assets = true).unwrap();
        (dir, w)
    }

    #[test]
    fn saved_inside_app_with_the_right_ending() {
        let (_d, w) = ws();
        let (p, rel) = save_path(&w, "Assets/Models/crate.glb", "glb").unwrap();
        assert_eq!(rel, "Assets/Models/crate.glb");
        assert!(p.starts_with(w.app_dir()));
        assert_eq!(save_path(&w, "app/Assets/sky.png", "png").unwrap().1, "Assets/sky.png", "paths from the workspace mean the same place");
        assert!(save_path(&w, "Assets/crate.png", "glb").is_err(), "the ending must match");
        assert!(save_path(&w, "../../evil.glb", "glb").is_err(), "nothing outside app/");
        assert!(image_source(&w, "../../../secret.png").is_err(), "pictures come from the project or the web");
        assert_eq!(image_source(&w, "https://v3.fal.media/x.png").unwrap(), "https://v3.fal.media/x.png");
    }

    #[test]
    fn the_summaries_read_the_asset_table() {
        // The default picture model's name and price, and the default 3D model's.
        assert_eq!(
            summaries().0,
            "Make a picture with fal.ai (Nano Banana Pro) and save it as a PNG inside app/: a texture, a sky or background, an icon, a title screen or concept art. shape: square (1024x1024, default), wide (1024x576) or tall (576x1024). Costs about $0.15, counted against the project's asset budget. Describe original designs in the original's style; never ask for recognisable characters, logos or brand artwork. Returns where it was saved, the cost and the budget left."
        );
        assert_eq!(
            summaries().1,
            "Make a game-ready, low-poly 3D model (GLB) with fal.ai (Tripo P1) and save it inside app/. Give a prompt (a picture is made first, then turned into the model) or an image (a web address, or a picture inside the project such as reference/picture-1.png). faces caps the face count (48 to 20000, default 3000): about 500-1500 for small props and pickups, 2000-5000 for weapons, furniture and vehicles, 6000-15000 for main characters; fewer faces run faster, so use the fewest that still look right. textured (default true) gives colours and surfaces. A textured model costs $0.50 plus $0.15 for the picture, counted against the project's asset budget; it takes a minute or two. Describe one original object per model; never ask for recognisable characters, logos or brand artwork. Returns where it was saved, the cost and the budget left."
        );
    }

    /// Stands in for fal.ai: records each request's endpoint and answers with a few bytes.
    #[derive(Default)]
    struct StandIn(craft_anything_platform::sync::Mutex<Vec<String>>);

    impl craft_anything_engines::assets::AssetProvider for StandIn {
        fn id(&self) -> &'static str {
            "fal"
        }
        fn name(&self) -> &'static str {
            "stand-in"
        }
        fn generate(&self, key: &str, req: &AssetRequest) -> Result<Generated, ToolError> {
            assert_eq!(key, "k-1");
            let (endpoint, bytes) = match req {
                AssetRequest::Image { model, .. } => (model.endpoint.clone(), b"png".to_vec()),
                AssetRequest::Model3d { model, image_url, .. } => {
                    assert_eq!(*image_url, "https://stand-in/picture.png", "the model is made from the picture");
                    (model.endpoint.clone(), b"glb".to_vec())
                }
                _ => return Err(ToolError::invalid("the stand-in makes pictures and 3D models only")),
            };
            self.0.lock().unwrap().push(endpoint);
            Ok(Generated { url: "https://stand-in/picture.png".into(), bytes, cost_usd: req.listed_cost() })
        }
    }

    #[test]
    fn review_nested_model_picture_uses_the_same_resolved_folder() {
        let (_d, w) = ws();
        let stand_in = std::sync::Arc::new(StandIn::default());
        let mut providers = AssetProviders::built_in();
        providers.register(stand_in.clone());
        let mut session = crate::testing::session();
        session.settings.assets.image_model = Some("flux-schnell".into());
        let e = crate::Engine::new(session);
        e.session().ext.insert(std::sync::Arc::new(InboxDir(w.inbox_dir())));
        e.session().ext.insert(std::sync::Arc::new(AssetKeys([("fal".to_string(), "k-1".to_string())].into())));
        e.session().ext.insert(std::sync::Arc::new(providers));
        let out = e
            .call("assets_model_generate", json!({"prompt": "a crate", "save_as": "Assets/../app/crate.Glb"}), crate::CallOptions::new(crate::Caller::Mcp))
            .unwrap();
        let ToolOutput::Value(v) = out else { panic!("{out:?}") };
        assert_eq!(v["saved"], "app/crate.Glb");
        assert_eq!(v["picture"], "app/crate.png");
        assert_eq!(*stand_in.0.lock().unwrap(), vec!["fal-ai/flux/schnell".to_string(), "tripo3d/p1/image-to-3d".to_string()], "the configured picture model");
        assert_eq!(std::fs::read(w.app_dir().join("app/crate.Glb")).unwrap(), b"glb");
        assert_eq!(std::fs::read(w.app_dir().join("app/crate.png")).unwrap(), b"png");
        assert!(!w.app_dir().join("crate.Glb.png").exists());
        let spent = w.assets_spent();
        assert!((spent - (0.50 + 0.003 * 1.048576)).abs() < 1e-9, "{spent}");
        assert_eq!(w.assets().len(), 2);
    }

    #[test]
    fn a_model_from_a_prompt_through_the_provider_registry() {
        let (_d, w) = ws();
        let stand_in = std::sync::Arc::new(StandIn::default());
        let mut providers = AssetProviders::built_in();
        providers.register(stand_in.clone());
        let mut session = crate::testing::session();
        session.settings.assets.image_model = Some("flux-schnell".into());
        let e = crate::Engine::new(session);
        e.session().ext.insert(std::sync::Arc::new(InboxDir(w.inbox_dir())));
        e.session().ext.insert(std::sync::Arc::new(AssetKeys([("fal".to_string(), "k-1".to_string())].into())));
        e.session().ext.insert(std::sync::Arc::new(providers));
        let out =
            e.call("assets_model_generate", json!({"prompt": "a crate", "save_as": "Assets/crate.glb"}), crate::CallOptions::new(crate::Caller::Mcp)).unwrap();
        let ToolOutput::Value(v) = out else { panic!("{out:?}") };
        assert_eq!(v["saved"], "Assets/crate.glb");
        assert_eq!(v["picture"], "Assets/crate.png");
        assert_eq!(*stand_in.0.lock().unwrap(), vec!["fal-ai/flux/schnell".to_string(), "tripo3d/p1/image-to-3d".to_string()], "the configured picture model");
        assert_eq!(std::fs::read(w.app_dir().join("Assets/crate.glb")).unwrap(), b"glb");
        let spent = w.assets_spent();
        assert!((spent - (0.50 + 0.003 * 1.048576)).abs() < 1e-9, "{spent}");
        assert_eq!(w.assets().len(), 2);
    }

    #[test]
    fn a_key_for_another_provider_doesnt_pay_this_one() {
        let (_d, w) = ws();
        let e = crate::Engine::new(crate::testing::session());
        e.session().ext.insert(std::sync::Arc::new(InboxDir(w.inbox_dir())));
        e.session().ext.insert(std::sync::Arc::new(AssetKeys([("fal".to_string(), " ".to_string())].into())));
        let err =
            e.call("assets_image_generate", json!({"prompt": "a crate", "save_as": "crate.png"}), crate::CallOptions::new(crate::Caller::Mcp)).err().unwrap();
        assert!(err.code == ErrorCode::BadSettings, "a blank key is no key");
        let mut providers = AssetProviders::built_in();
        providers.register(std::sync::Arc::new(Named("other")));
        e.session().ext.insert(std::sync::Arc::new(providers));
        e.session().ext.insert(std::sync::Arc::new(AssetKeys([("other".to_string(), "o-1".to_string())].into())));
        let err =
            e.call("assets_image_generate", json!({"prompt": "a crate", "save_as": "crate.png"}), crate::CallOptions::new(crate::Caller::Mcp)).err().unwrap();
        assert_eq!(err.code, ErrorCode::BadSettings);
        assert!(err.message.contains("No fal.ai key"), "{}", err.message);
        assert!(w.assets().is_empty() && Inbox::new(w.inbox_dir()).pending().is_empty(), "nothing asked or spent");
    }

    /// A provider that serves nothing in the catalogue.
    struct Named(&'static str);

    impl craft_anything_engines::assets::AssetProvider for Named {
        fn id(&self) -> &'static str {
            self.0
        }
        fn name(&self) -> &'static str {
            self.0
        }
        fn generate(&self, _key: &str, _req: &AssetRequest) -> Result<Generated, ToolError> {
            Err(ToolError::invalid("not here"))
        }
    }

    /// #923: the CLI and a plain tool server load no keys, and "no key" sent people to add one they had.
    #[test]
    fn outside_a_project_it_says_so_and_not_that_there_is_no_key() {
        let e = crate::Engine::new(crate::testing::session());
        let err =
            e.call("assets_image_generate", json!({"prompt": "a crate", "save_as": "crate.png"}), crate::CallOptions::new(crate::Caller::Cli)).err().unwrap();
        assert_eq!(err.code, ErrorCode::FeatureMissing);
        assert!(err.message.contains("inside a Craft Anything project"), "{}", err.message);
    }

    #[test]
    fn without_a_key_it_says_to_use_simple_shapes() {
        let (_d, w) = ws();
        let e = crate::Engine::new(crate::testing::session());
        e.session().ext.insert(std::sync::Arc::new(InboxDir(w.inbox_dir())));
        let err =
            e.call("assets_image_generate", json!({"prompt": "a crate", "save_as": "crate.png"}), crate::CallOptions::new(crate::Caller::Mcp)).err().unwrap();
        assert_eq!(err.code, ErrorCode::BadSettings);
        assert!(err.remediation.unwrap_or_default().contains("simple shapes"));
        let err =
            e.call("assets_model_generate", json!({"prompt": "a crate", "save_as": "crate.glb", "faces": 40_000}), crate::CallOptions::new(crate::Caller::Mcp));
        assert!(err.err().unwrap().message.contains("faces must be 48 to 20000"), "Tripo P1's face limit");
    }

    #[test]
    fn nothing_is_generated_unless_the_project_allows_it() {
        let (_d, mut w) = ws();
        w.set_person(|m| m.generate_assets = false).unwrap();
        let e = crate::Engine::new(crate::testing::session());
        e.session().ext.insert(std::sync::Arc::new(InboxDir(w.inbox_dir())));
        e.session().ext.insert(std::sync::Arc::new(AssetKeys([("fal".to_string(), "k-1".to_string())].into())));
        let err =
            e.call("assets_image_generate", json!({"prompt": "a crate", "save_as": "crate.png"}), crate::CallOptions::new(crate::Caller::Mcp)).err().unwrap();
        assert_eq!(err.code, ErrorCode::NoPermission, "a key alone isn't the person's choice");
        assert!(err.remediation.unwrap_or_default().contains("simple shapes"));
        assert!(w.assets().is_empty() && Inbox::new(w.inbox_dir()).pending().is_empty(), "nothing asked or spent");
    }

    #[test]
    fn the_budget_asks_before_going_over_and_remembers_always() {
        let (_d, mut w) = ws();
        w.record_asset(AssetRecord { file: "a.glb".into(), kind: "model".into(), prompt: "x".into(), cost_usd: 4.80, at_ms: 0 }).unwrap();
        let inbox = Inbox::new(w.inbox_dir());
        let mut session = crate::testing::session();
        // Auto mode stops at the budget without asking.
        session.settings.auto_mode = true;
        {
            let mut ctx = Ctx { tool: "test", session: &mut session, cancel: crate::CancelToken::default(), progress: &|_| {}, caller: crate::Caller::Mcp };
            assert_eq!(within_budget(&mut ctx, &inbox, &mut w, 0.48).unwrap_err().code, ErrorCode::OverLimit);
            assert!(inbox.pending().is_empty(), "no question in Auto mode");
        }
        // Asking is what Auto mode switches off.
        session.settings.auto_mode = false;
        let mut ctx = Ctx { tool: "test", session: &mut session, cancel: crate::CancelToken::default(), progress: &|_| {}, caller: crate::Caller::Mcp };
        // Under the budget: no question.
        within_budget(&mut ctx, &inbox, &mut w, 0.03).unwrap();
        assert!(inbox.pending().is_empty());
        // Over it: asked; "no" stops, "always" lifts the cap for the project.
        let dir = w.inbox_dir();
        let answer = |allow: bool, always: bool| {
            let inbox = Inbox::new(dir.clone());
            std::thread::spawn(move || {
                for _ in 0..200 {
                    if let Some(r) = inbox.pending().first() {
                        assert!(r.title.contains("$0.48"), "{}", r.title);
                        inbox.answer(&r.id, &Answer { allow: Some(allow), always, ..Default::default() }).unwrap();
                        return;
                    }
                    std::thread::sleep(Duration::from_millis(25));
                }
                panic!("no question came");
            })
        };
        let t = answer(false, false);
        assert_eq!(within_budget(&mut ctx, &inbox, &mut w, 0.48).unwrap_err().code, ErrorCode::OverLimit);
        t.join().unwrap();
        let t = answer(true, true);
        within_budget(&mut ctx, &inbox, &mut w, 0.48).unwrap();
        t.join().unwrap();
        assert!(Workspace::open(&w.root).unwrap().manifest.allowed_actions.iter().any(|k| k == OVER_BUDGET));
        within_budget(&mut ctx, &inbox, &mut w, 10.0).unwrap();
        assert!(inbox.pending().is_empty(), "after \"always\" it doesn't ask again");
        assert!((w.assets_spent() - 4.80).abs() < 1e-9);
    }
}
