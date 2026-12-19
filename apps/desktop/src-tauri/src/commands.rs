//! The only functions the window can call. Each one takes ids, never file paths,
//! so a fault in the window cannot open or write files elsewhere.

use std::path::Path;
use std::path::PathBuf;
use tauri::{AppHandle, Manager, State};
use tauri_plugin_dialog::DialogExt;
use tauri_plugin_opener::OpenerExt;
use udm_assist::DataClass;
use udm_core::{DownloadId, DownloadState, policy::Candidate};
use udm_link::{
    protocol::Client,
    register::{self, Browser, CHROME_EXTENSION_ID, FIREFOX_EXTENSION_ID, Place},
    server::Link,
};
use udm_service::{
    AddOptions, Added, CategoryRule, Destination, LibraryItem, Options, Schedule, Service, ServiceError, Settings,
    SiteInfo, StoreError, ToolsState, View,
    assistant::{AiProvider, Help, NewProvider},
    site_rules::RulesInfo,
};

#[derive(serde::Serialize)]
pub struct Failure {
    message: String,
}
impl From<ServiceError> for Failure {
    fn from(e: ServiceError) -> Self {
        Self { message: e.to_string() }
    }
}
impl From<StoreError> for Failure {
    fn from(e: StoreError) -> Self {
        Self { message: e.to_string() }
    }
}
fn fail(message: impl ToString) -> Failure {
    Failure { message: message.to_string() }
}
type Reply<T> = Result<T, Failure>;
type Svc<'a> = State<'a, Service>;

#[tauri::command(async)]
pub fn list_downloads(s: Svc) -> Reply<Vec<View>> {
    Ok(s.list()?)
}
#[tauri::command(async)]
pub fn add_download(s: Svc, candidate: Candidate, options: AddOptions) -> Reply<Added> {
    Ok(s.add(candidate, options)?)
}
#[tauri::command]
pub async fn list_options(s: Svc<'_>, candidate: Candidate, private_confirmed: bool) -> Reply<Options> {
    Ok(s.options(candidate, private_confirmed).await?)
}
/// Describes a page of a known website, after the user tried to download it.
#[tauri::command]
pub async fn describe_site(s: Svc<'_>, url: String) -> Reply<Option<SiteInfo>> {
    Ok(s.describe_site(&url, 512 << 10).await)
}
/// Opens the website's own page for getting files. The window cannot choose it.
#[tauri::command(async)]
pub fn open_official(app: AppHandle, site: String) -> Reply<()> {
    let page = udm_sites::by_id(&site).and_then(|s| s.official()).ok_or_else(|| fail("There is no page to open."))?;
    app.opener().open_url(page.url, None::<&str>).map_err(fail)
}
#[tauri::command]
pub async fn pause_download(s: Svc<'_>, id: DownloadId) -> Reply<()> {
    Ok(s.pause(id).await?)
}
#[tauri::command(async)]
pub fn resume_download(s: Svc, id: DownloadId) -> Reply<()> {
    Ok(s.resume(id)?)
}
#[tauri::command]
pub async fn cancel_download(s: Svc<'_>, id: DownloadId) -> Reply<()> {
    Ok(s.cancel(id).await?)
}
#[tauri::command]
pub async fn remove_download(s: Svc<'_>, id: DownloadId) -> Reply<()> {
    Ok(s.remove(id).await?)
}
#[tauri::command(async)]
pub fn replace_link(s: Svc, id: DownloadId, url: String, private_confirmed: bool) -> Reply<Added> {
    Ok(s.replace_link(id, &url, private_confirmed)?)
}
#[tauri::command(async)]
pub fn set_priority(s: Svc, id: DownloadId, priority: i64) -> Reply<()> {
    Ok(s.set_priority(id, priority)?)
}
#[tauri::command(async)]
pub fn set_download_schedule(s: Svc, id: DownloadId, schedule_id: Option<i64>) -> Reply<()> {
    Ok(s.set_schedule(id, schedule_id)?)
}

/// Programs are shown in their folder instead of being started with one click.
fn is_program(path: &Path) -> bool {
    const PROGRAMS: [&str; 24] = [
        "exe", "msi", "bat", "cmd", "com", "scr", "ps1", "vbs", "js", "jse", "wsf", "hta", "lnk", "reg", "jar", "app",
        "pkg", "command", "sh", "terminal", "desktop", "appimage", "run", "workflow",
    ];
    path.extension().is_some_and(|e| PROGRAMS.contains(&e.to_string_lossy().to_ascii_lowercase().as_str()))
}
fn open(app: &AppHandle, path: &str) -> Reply<()> {
    if !Path::new(path).exists() {
        return Err(fail("The file was moved or deleted."));
    }
    if is_program(Path::new(path)) {
        app.opener().reveal_item_in_dir(path).map_err(fail)
    } else {
        app.opener().open_path(path, None::<&str>).map_err(fail)
    }
}
fn finished(s: &Service, id: DownloadId) -> Reply<String> {
    let v = s.get(id)?;
    if v.state == DownloadState::Completed { Ok(v.path) } else { Err(fail("The download is not finished.")) }
}
#[tauri::command(async)]
pub fn open_download(app: AppHandle, s: Svc, id: DownloadId) -> Reply<()> {
    open(&app, &finished(&s, id)?)
}
#[tauri::command(async)]
pub fn reveal_download(app: AppHandle, s: Svc, id: DownloadId) -> Reply<()> {
    let path = finished(&s, id)?;
    if !Path::new(&path).exists() {
        return Err(fail("The file was moved or deleted."));
    }
    app.opener().reveal_item_in_dir(path).map_err(fail)
}
#[tauri::command(async)]
pub fn open_library_item(app: AppHandle, s: Svc, id: i64) -> Reply<()> {
    let item = s.library("")?.into_iter().find(|i| i.id == id).ok_or_else(|| fail("This file is no longer listed."))?;
    open(&app, &item.path)
}

#[tauri::command(async)]
pub fn get_settings(s: Svc) -> Settings {
    s.settings()
}
#[tauri::command(async)]
pub fn save_settings(s: Svc, settings: Settings) -> Reply<Settings> {
    Ok(s.set_settings(settings)?)
}
#[tauri::command(async)]
pub fn list_destinations(s: Svc) -> Reply<Vec<Destination>> {
    Ok(s.store().destinations()?)
}
/// The person picks the folder in the system dialog.
#[tauri::command(async)]
pub fn choose_destination(app: AppHandle, s: Svc, make_default: bool) -> Reply<Option<i64>> {
    let Some(picked) = app.dialog().file().blocking_pick_folder() else { return Ok(None) };
    let path = picked.into_path().map_err(fail)?;
    let label = path.file_name().map_or_else(|| path.to_string_lossy(), |n| n.to_string_lossy()).into_owned();
    Ok(Some(s.store().add_destination(&label, &path.to_string_lossy(), make_default)?))
}
#[tauri::command(async)]
pub fn list_library(s: Svc, search: String) -> Reply<Vec<LibraryItem>> {
    Ok(s.library(&search)?)
}
#[tauri::command(async)]
pub fn list_schedules(s: Svc) -> Reply<Vec<Schedule>> {
    Ok(s.store().schedules()?)
}
#[tauri::command(async)]
pub fn save_schedule(s: Svc, schedule: Schedule) -> Reply<i64> {
    Ok(s.save_schedule(&schedule)?)
}
#[tauri::command(async)]
pub fn delete_schedule(s: Svc, id: i64) -> Reply<()> {
    Ok(s.store().delete_schedule(id)?)
}
#[tauri::command(async)]
pub fn list_category_rules(s: Svc) -> Reply<Vec<CategoryRule>> {
    Ok(s.store().category_rules()?)
}
#[tauri::command(async)]
pub fn save_category_rules(s: Svc, rules: Vec<CategoryRule>) -> Reply<()> {
    Ok(s.store().set_category_rules(&rules)?)
}

// Browsers

pub struct Browsers(pub Option<Link>);

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BrowserRow {
    name: &'static str,
    connected: bool,
    with_chrome: bool,
}
#[derive(serde::Serialize)]
pub struct Extension {
    #[serde(flatten)]
    client: Client,
    /// The id belongs to the extension made for this app.
    ours: bool,
}
#[derive(serde::Serialize)]
pub struct BrowserState {
    available: bool,
    browsers: Vec<BrowserRow>,
    waiting: Vec<Extension>,
    approved: Vec<Extension>,
}

/// The host program sits next to the app's own program.
fn host_program() -> Reply<PathBuf> {
    let name = if cfg!(windows) { "udm-host.exe" } else { "udm-host" };
    Ok(std::env::current_exe().map_err(fail)?.with_file_name(name))
}
fn place(app: &AppHandle) -> Reply<Place> {
    Ok(Place::user(app.path().home_dir().map_err(fail)?))
}
fn with_owner(client: Client) -> Extension {
    let ours = matches!(
        (client.browser.as_str(), client.extension_id.as_str()),
        ("chromium", CHROME_EXTENSION_ID) | ("firefox", FIREFOX_EXTENSION_ID)
    );
    Extension { client, ours }
}

#[tauri::command(async)]
pub fn browser_state(app: AppHandle, s: Svc, b: State<Browsers>) -> Reply<BrowserState> {
    let place = place(&app)?;
    let host = host_program()?;
    let approved = s.store().clients()?;
    Ok(BrowserState {
        available: b.0.is_some(),
        browsers: Browser::ALL
            .into_iter()
            .filter(|b| b.is_installed(&place))
            .map(|b| BrowserRow {
                name: b.name(),
                connected: b.is_connected(&place, &host),
                with_chrome: b.shares_chrome_folder(),
            })
            .collect(),
        waiting: b.0.as_ref().map(|l| l.waiting()).unwrap_or_default().into_iter().map(with_owner).collect(),
        approved: approved
            .into_iter()
            .map(|(browser, extension_id)| with_owner(Client { browser, extension_id }))
            .collect(),
    })
}
#[tauri::command(async)]
pub fn connect_browser(app: AppHandle, name: String) -> Reply<()> {
    let browser = Browser::from_name(&name).ok_or_else(|| fail("This browser is not supported."))?;
    register::connect(browser, &place(&app)?, &host_program()?).map_err(fail)?;
    Ok(())
}
#[tauri::command(async)]
pub fn disconnect_browser(app: AppHandle, name: String) -> Reply<()> {
    let browser = Browser::from_name(&name).ok_or_else(|| fail("This browser is not supported."))?;
    register::disconnect(browser, &place(&app)?).map_err(fail)
}
#[tauri::command(async)]
pub fn decide_extension(b: State<Browsers>, client: Client, approve: bool) -> Reply<()> {
    match &b.0 {
        Some(link) => Ok(link.decide(&client, approve)?),
        None => Err(fail("The browser connection is off.")),
    }
}
#[tauri::command(async)]
pub fn revoke_extension(s: Svc, client: Client) -> Reply<()> {
    Ok(s.store().revoke_client(&client.browser, &client.extension_id)?)
}

// Site rules

/// The exact file the user was shown, so nothing can change before they agree.
#[derive(Default)]
pub struct PendingRules(std::sync::Mutex<Option<Vec<u8>>>);

#[tauri::command(async)]
pub fn list_rules(s: Svc) -> Reply<Vec<RulesInfo>> {
    Ok(s.rules()?)
}
#[tauri::command(async)]
pub fn choose_rules(app: AppHandle, s: Svc, pending: State<PendingRules>) -> Reply<Option<RulesInfo>> {
    let Some(picked) = app.dialog().file().add_filter("Site rules", &["json"]).blocking_pick_file() else {
        return Ok(None);
    };
    let file = std::fs::read(picked.into_path().map_err(fail)?).map_err(fail)?;
    let info = s.inspect_rules(&file)?;
    *pending.0.lock().unwrap() = Some(file);
    Ok(Some(info))
}
#[tauri::command(async)]
pub fn install_rules(s: Svc, pending: State<PendingRules>, agree: bool) -> Reply<()> {
    let file = pending.0.lock().unwrap().take();
    match file {
        Some(file) if agree => Ok(s.install_rules(&file)?),
        _ => Ok(()),
    }
}
#[tauri::command(async)]
pub fn enable_rules(s: Svc, id: String, on: bool) -> Reply<()> {
    Ok(s.store().enable_rules(&id, on)?)
}
#[tauri::command(async)]
pub fn remove_rules(s: Svc, id: String) -> Reply<()> {
    Ok(s.store().remove_rules(&id)?)
}

// Website downloads

#[tauri::command(async)]
pub fn website_tools(s: Svc) -> ToolsState {
    s.tools()
}
/// The window shows what will be fetched before it calls this.
#[tauri::command]
pub async fn turn_website_tools(s: Svc<'_>, on: bool) -> Reply<ToolsState> {
    Ok(s.turn_tools(on).await?)
}
#[tauri::command]
pub async fn update_website_tools(s: Svc<'_>) -> Reply<ToolsState> {
    Ok(s.update_tools().await?)
}

// Assistant

#[tauri::command(async)]
pub fn get_assistant(s: Svc) -> Reply<Option<AiProvider>> {
    Ok(s.provider()?)
}
#[tauri::command(async)]
pub fn set_assistant(s: Svc, provider: NewProvider) -> Reply<()> {
    Ok(s.set_provider(provider)?)
}
#[tauri::command(async)]
pub fn remove_assistant(s: Svc) -> Reply<()> {
    Ok(s.remove_provider()?)
}
#[tauri::command(async)]
pub fn allow_assistant_data(s: Svc, class: DataClass, allowed: bool) -> Reply<()> {
    Ok(s.allow_data(class, allowed)?)
}
#[tauri::command]
pub async fn explain_failure(s: Svc<'_>, id: DownloadId) -> Reply<Help> {
    Ok(s.explain_failure(id).await?)
}
#[tauri::command]
pub async fn suggest_name(s: Svc<'_>, name: String) -> Reply<Help> {
    Ok(s.suggest_name(&name).await?)
}
