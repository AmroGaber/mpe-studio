use crate::model::{CatalogEntry, CatalogIndex, ParserDraft};
use anyhow::{anyhow, Context, Result};
use base64::Engine;
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};

pub fn bundled_catalog_dir() -> PathBuf {
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let beside = dir.join("catalog");
            if beside.join("catalog.json").exists() {
                return beside;
            }
        }
    }
    PathBuf::from("catalog")
}

pub fn load_local_index(dir: &Path) -> Result<CatalogIndex> {
    let text = fs::read_to_string(dir.join("catalog.json"))
        .with_context(|| format!("Could not read {}", dir.join("catalog.json").display()))?;
    Ok(serde_json::from_str(&text)?)
}

pub fn load_local_parser(dir: &Path, entry: &CatalogEntry) -> Result<(ParserDraft, String)> {
    let parser_dir = dir.join(&entry.path);
    let parser_text = fs::read_to_string(parser_dir.join("parser.json"))?;
    let mut draft: ParserDraft = serde_json::from_str(&parser_text)?;
    let guide = fs::read_to_string(parser_dir.join("GUIDE.md")).unwrap_or_default();
    if draft.guide.trim().is_empty() {
        draft.guide = guide.clone();
    }
    if draft.sample_logs.is_empty() {
        if let Ok(samples) = fs::read_to_string(parser_dir.join("samples.log")) {
            draft.sample_logs = samples
                .lines()
                .map(str::trim)
                .filter(|l| !l.is_empty())
                .map(ToOwned::to_owned)
                .collect();
        }
    }
    Ok((draft, guide))
}

pub fn github_raw_url(owner: &str, repo: &str, branch: &str, path: &str) -> String {
    format!(
        "https://raw.githubusercontent.com/{owner}/{repo}/{branch}/{}",
        path.trim_start_matches('/')
    )
}

pub fn fetch_remote_index(owner: &str, repo: &str, branch: &str) -> Result<CatalogIndex> {
    if owner.trim().is_empty() {
        return Err(anyhow!(
            "Set the GitHub catalog owner in the Community tab before downloading online parsers."
        ));
    }
    let url = github_raw_url(owner, repo, branch, "catalog.json");
    let text = ureq::get(&url)
        .call()
        .with_context(|| format!("Could not download {url}"))?
        .into_string()?;
    Ok(serde_json::from_str(&text)?)
}

pub fn fetch_remote_parser(
    owner: &str,
    repo: &str,
    branch: &str,
    entry: &CatalogEntry,
) -> Result<(ParserDraft, String)> {
    let base = entry.path.trim_end_matches('/');
    let parser_url = github_raw_url(owner, repo, branch, &format!("{base}/parser.json"));
    let parser_text = ureq::get(&parser_url)
        .call()
        .with_context(|| format!("Could not download {parser_url}"))?
        .into_string()?;
    let mut draft: ParserDraft = serde_json::from_str(&parser_text)?;
    let guide_url = github_raw_url(owner, repo, branch, &format!("{base}/GUIDE.md"));
    let guide = ureq::get(&guide_url)
        .call()
        .ok()
        .and_then(|r| r.into_string().ok())
        .unwrap_or_default();
    if draft.guide.trim().is_empty() {
        draft.guide = guide.clone();
    }
    if draft.sample_logs.is_empty() {
        let samples_url = github_raw_url(owner, repo, branch, &format!("{base}/samples.log"));
        if let Ok(resp) = ureq::get(&samples_url).call() {
            if let Ok(samples) = resp.into_string() {
                draft.sample_logs = samples
                    .lines()
                    .map(str::trim)
                    .filter(|l| !l.is_empty())
                    .map(ToOwned::to_owned)
                    .collect();
            }
        }
    }
    Ok((draft, guide))
}

pub fn save_local_draft(path: &Path, draft: &ParserDraft) -> Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(path, serde_json::to_string_pretty(draft)?)?;
    Ok(())
}

pub fn load_local_draft(path: &Path) -> Result<ParserDraft> {
    let text = fs::read_to_string(path)?;
    Ok(serde_json::from_str(&text)?)
}

pub fn submit_parser_pr(
    owner: &str,
    repo: &str,
    branch: &str,
    token: &str,
    username: &str,
    draft: &ParserDraft,
) -> Result<String> {
    if owner.trim().is_empty() || repo.trim().is_empty() {
        return Err(anyhow!("Catalog owner and repository are required."));
    }
    if token.trim().is_empty() || username.trim().is_empty() {
        return Err(anyhow!("GitHub username and token are required to submit."));
    }

    let id = slug(&draft.id, &draft.name);
    let api = |path: &str| format!("https://api.github.com{path}");
    let agent_get = |url: String| {
        ureq::get(&url)
            .set("Authorization", &format!("Bearer {token}"))
            .set("User-Agent", "mpe-studio")
            .set("Accept", "application/vnd.github+json")
    };
    let agent_post = |url: String, body: Value| {
        ureq::post(&url)
            .set("Authorization", &format!("Bearer {token}"))
            .set("User-Agent", "mpe-studio")
            .set("Accept", "application/vnd.github+json")
            .send_json(body)
    };

    // Ensure a fork exists for the submitting user.
    let _ = agent_post(
        api(&format!("/repos/{owner}/{repo}/forks")),
        json!({}),
    );

    let fork_owner = username;
    let fork_repo = repo;
    wait_for_repo(fork_owner, fork_repo, token)?;

    let base_ref: Value = agent_get(api(&format!(
        "/repos/{fork_owner}/{fork_repo}/git/ref/heads/{branch}"
    )))
    .call()
    .or_else(|_| {
        agent_get(api(&format!("/repos/{owner}/{repo}/git/ref/heads/{branch}"))).call()
    })
    .context("Could not read the catalog default branch")?
    .into_json()?;
    let base_sha = base_ref["object"]["sha"]
        .as_str()
        .ok_or_else(|| anyhow!("GitHub did not return a branch SHA"))?
        .to_string();

    let new_branch = format!("parser/{id}-{}", chrono::Utc::now().format("%Y%m%d%H%M%S"));
    let _ = agent_post(
        api(&format!("/repos/{fork_owner}/{fork_repo}/git/refs")),
        json!({
            "ref": format!("refs/heads/{new_branch}"),
            "sha": base_sha
        }),
    );

    let parser_json = serde_json::to_string_pretty(draft)?;
    let guide = if draft.guide.trim().is_empty() {
        format!(
            "# {}\n\nAuthor: {username}\n\nLog source type: {}\n\n{}\n",
            draft.name, draft.log_source_type, draft.description
        )
    } else {
        draft.guide.clone()
    };
    let samples = draft.sample_logs.join("\n");

    put_file(
        token,
        fork_owner,
        fork_repo,
        &new_branch,
        &format!("parsers/{id}/parser.json"),
        &parser_json,
        &format!("Add parser {id}"),
    )?;
    put_file(
        token,
        fork_owner,
        fork_repo,
        &new_branch,
        &format!("parsers/{id}/GUIDE.md"),
        &guide,
        &format!("Add guide for {id}"),
    )?;
    if !samples.trim().is_empty() {
        put_file(
            token,
            fork_owner,
            fork_repo,
            &new_branch,
            &format!("parsers/{id}/samples.log"),
            &samples,
            &format!("Add samples for {id}"),
        )?;
    }

    let mut index = fetch_remote_index(owner, repo, branch).unwrap_or(CatalogIndex {
        name: "LogRhythm community parsers".into(),
        parsers: Vec::new(),
    });
    index.parsers.retain(|p| p.id != id);
    index.parsers.push(CatalogEntry {
        id: id.clone(),
        title: draft.name.clone(),
        vendor: draft.vendor.clone(),
        log_source_type: draft.log_source_type.clone(),
        author: username.to_string(),
        version: draft.version.clone(),
        path: format!("parsers/{id}"),
    });
    put_file(
        token,
        fork_owner,
        fork_repo,
        &new_branch,
        "catalog.json",
        &serde_json::to_string_pretty(&index)?,
        &format!("Index parser {id}"),
    )?;

    let pr: Value = agent_post(
        api(&format!("/repos/{owner}/{repo}/pulls")),
        json!({
            "title": format!("Add parser: {}", draft.name),
            "head": format!("{fork_owner}:{new_branch}"),
            "base": branch,
            "body": format!(
                "Community parser submitted by @{username}.\n\n- Id: `{id}`\n- Log source type: {}\n- Vendor: {}\n",
                draft.log_source_type, draft.vendor
            )
        }),
    )
    .context("Could not open the pull request")?
    .into_json()?;

    pr["html_url"]
        .as_str()
        .map(ToOwned::to_owned)
        .ok_or_else(|| anyhow!("GitHub created the pull request but returned no URL"))
}

fn put_file(
    token: &str,
    owner: &str,
    repo: &str,
    branch: &str,
    path: &str,
    content: &str,
    message: &str,
) -> Result<()> {
    let url = format!("https://api.github.com/repos/{owner}/{repo}/contents/{path}");
    let mut body = json!({
        "message": message,
        "content": base64::engine::general_purpose::STANDARD.encode(content.as_bytes()),
        "branch": branch
    });
    if let Ok(resp) = ureq::get(&url)
        .set("Authorization", &format!("Bearer {token}"))
        .set("User-Agent", "mpe-studio")
        .query("ref", branch)
        .call()
    {
        if let Ok(existing) = resp.into_json::<Value>() {
            if let Some(sha) = existing["sha"].as_str() {
                body["sha"] = json!(sha);
            }
        }
    }
    ureq::put(&url)
        .set("Authorization", &format!("Bearer {token}"))
        .set("User-Agent", "mpe-studio")
        .set("Accept", "application/vnd.github+json")
        .send_json(body)
        .with_context(|| format!("Could not write {path} to {owner}/{repo}"))?;
    Ok(())
}

fn wait_for_repo(owner: &str, repo: &str, token: &str) -> Result<()> {
    for _ in 0..8 {
        let url = format!("https://api.github.com/repos/{owner}/{repo}");
        if ureq::get(&url)
            .set("Authorization", &format!("Bearer {token}"))
            .set("User-Agent", "mpe-studio")
            .call()
            .is_ok()
        {
            return Ok(());
        }
        std::thread::sleep(std::time::Duration::from_millis(750));
    }
    Err(anyhow!(
        "GitHub fork {owner}/{repo} is not ready yet. Retry submit in a few seconds."
    ))
}

fn slug(id: &str, name: &str) -> String {
    let source = if id.trim().is_empty() || id == "untitled" {
        name
    } else {
        id
    };
    let mut out = String::new();
    for c in source.chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c.to_ascii_lowercase());
        } else if !out.ends_with('-') {
            out.push('-');
        }
    }
    out.trim_matches('-').to_string()
}
