//! Issue 037, parts 2–3: run one GGUF model over one meeting folder with a
//! prompt file, and report timings.
//!
//! Usage: enhance <gguf> <meeting folder> <prompt.md> <out.md> [n_ctx]
//!
//! The prompt file has a `# System` and a `# User` section; `{title}`,
//! `{date}`, `{notes}` and `{transcript}` in the user section are filled from
//! the meeting folder. Greedy sampling, so a rerun gives the same text.

use std::io::Write;
use std::num::NonZeroU32;
use std::path::Path;
use std::time::Instant;

use llama_cpp_2::context::params::LlamaContextParams;
use llama_cpp_2::llama_backend::LlamaBackend;
use llama_cpp_2::llama_batch::LlamaBatch;
use llama_cpp_2::model::params::LlamaModelParams;
use llama_cpp_2::model::{LlamaChatMessage, LlamaModel};
use llama_cpp_2::sampling::LlamaSampler;

const BATCH: usize = 512;
const MAX_NEW: usize = 2048;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 5 {
        eprintln!("usage: enhance <gguf> <meeting folder> <prompt.md> <out.md> [n_ctx]");
        std::process::exit(2);
    }
    let (gguf, folder, prompt_path, out_path) = (&args[1], Path::new(&args[2]), &args[3], &args[4]);
    let n_ctx: u32 = args.get(5).map(|s| s.parse().expect("n_ctx")).unwrap_or(16384);

    let (system, user) = build_prompt(folder, &std::fs::read_to_string(prompt_path).expect("prompt"));

    let mut backend = LlamaBackend::init().expect("backend");
    backend.void_logs();
    let t_load = Instant::now();
    // With SPIKE_NO_MMAP the weights are read into memory instead of mapped
    // from the file, so the process's peak footprint counts them.
    let no_mmap = std::env::var_os("SPIKE_NO_MMAP").is_some();
    let params = LlamaModelParams::default().with_n_gpu_layers(1000).with_use_mmap(!no_mmap);
    let model = LlamaModel::load_from_file(&backend, gguf, &params).expect("load");
    let load = t_load.elapsed();

    let ctx_params = LlamaContextParams::default()
        .with_n_ctx(NonZeroU32::new(n_ctx))
        .with_n_batch(BATCH as u32);
    let mut ctx = model.new_context(&backend, ctx_params).expect("context");

    let tmpl = model.chat_template(None).expect("model has no chat template");
    let chat = [
        LlamaChatMessage::new("system".into(), system.clone()).unwrap(),
        LlamaChatMessage::new("user".into(), user.clone()).unwrap(),
    ];
    // llama.cpp's built-in template matching (not a Jinja engine) does not
    // know Gemma 4's turn format; build that one by hand, as its template
    // renders it with thinking off. BOS is added at tokenizing.
    let mut add_bos = false;
    let mut text = match model.apply_chat_template(&tmpl, &chat, true) {
        Ok(t) => t,
        Err(e) if tmpl_text(&tmpl).contains("<|turn>") => {
            eprintln!("built-in template failed ({e:?}); using Gemma 4 turn format");
            add_bos = true;
            format!("<|turn>system\n{system}<turn|>\n<|turn>user\n{user}<turn|>\n<|turn>model\n")
        }
        Err(e) => panic!("apply template: {e:?}"),
    };
    // Qwen-style templates think first unless handed an empty thought.
    let thinking = tmpl_text(&tmpl).contains("<think>") && std::env::var_os("SPIKE_NO_THINK_PATCH").is_none();
    if thinking {
        text.push_str("<think>\n\n</think>\n\n");
    }

    if std::env::var_os("SPIKE_DUMP_PROMPT").is_some() {
        let head: String = text.chars().take(400).collect();
        let tail: String = text.chars().rev().take(200).collect::<Vec<_>>().into_iter().rev().collect();
        eprintln!("--- prompt head ---\n{head}\n--- prompt tail ---\n{tail:?}\n---");
    }
    let vocab = model.vocab();
    let tokens = vocab.tokenize(text.as_bytes(), add_bos, true);
    assert!(tokens.len() + MAX_NEW <= n_ctx as usize, "prompt {} tokens does not fit n_ctx {n_ctx}", tokens.len());

    let t_prompt = Instant::now();
    let mut batch = LlamaBatch::new(BATCH, 1);
    for (chunk_index, chunk) in tokens.chunks(BATCH).enumerate() {
        batch.clear();
        let base = chunk_index * BATCH;
        for (i, tok) in chunk.iter().enumerate() {
            let pos = base + i;
            batch.add(*tok, pos as i32, &[0], pos == tokens.len() - 1).unwrap();
        }
        ctx.decode(&mut batch).expect("decode prompt");
    }
    let prompt_time = t_prompt.elapsed();

    let t_gen = Instant::now();
    let mut sampler = LlamaSampler::greedy();
    let mut out = Vec::new();
    let mut pos = tokens.len() as i32;
    let mut n_new = 0;
    let mut file = std::fs::File::create(out_path).expect("out");
    while n_new < MAX_NEW {
        let tok = sampler.sample(&ctx, batch.n_tokens() - 1);
        sampler.accept(tok);
        if vocab.is_eog(tok) {
            break;
        }
        let piece = vocab.token_to_piece(tok, false, None);
        file.write_all(&piece).unwrap();
        out.extend(piece);
        n_new += 1;
        batch.clear();
        batch.add(tok, pos, &[0], true).unwrap();
        pos += 1;
        ctx.decode(&mut batch).expect("decode");
    }
    let gen_time = t_gen.elapsed();
    drop(ctx);
    drop(model);

    println!(
        "model={} prompt_tokens={} new_tokens={} hit_max={} thinking_template={} load={:.1}s prompt={:.1}s ({:.0} tok/s) gen={:.1}s ({:.1} tok/s) total={:.1}s",
        Path::new(gguf).file_name().unwrap().to_string_lossy(),
        tokens.len(),
        n_new,
        n_new >= MAX_NEW,
        thinking,
        load.as_secs_f64(),
        prompt_time.as_secs_f64(),
        tokens.len() as f64 / prompt_time.as_secs_f64(),
        gen_time.as_secs_f64(),
        n_new as f64 / gen_time.as_secs_f64(),
        (load + prompt_time + gen_time).as_secs_f64(),
    );
}

fn tmpl_text(t: &llama_cpp_2::model::LlamaChatTemplate) -> String {
    t.to_string().unwrap_or_default()
}

fn build_prompt(folder: &Path, prompt: &str) -> (String, String) {
    let notes_md = std::fs::read_to_string(folder.join("notes.md")).expect("notes.md");
    let transcript = std::fs::read_to_string(folder.join("transcript.md")).expect("transcript.md");
    let (front, body) = split_frontmatter(&notes_md);
    let field = |k: &str| {
        front
            .lines()
            .find_map(|l| l.strip_prefix(&format!("{k}:")))
            .map(|v| v.trim().trim_matches('"').to_owned())
            .unwrap_or_default()
    };
    let notes = if body.trim().is_empty() { "(none)".to_owned() } else { body.trim().to_owned() };

    let system = section(prompt, "# System");
    let user = section(prompt, "# User")
        .replace("{title}", &field("title"))
        .replace("{date}", &field("date"))
        .replace("{notes}", &notes)
        .replace("{transcript}", transcript.trim());
    (system, user)
}

fn split_frontmatter(s: &str) -> (&str, &str) {
    if let Some(rest) = s.strip_prefix("---\n") {
        if let Some(end) = rest.find("\n---\n") {
            return (&rest[..end], &rest[end + 5..]);
        }
    }
    ("", s)
}

fn section(prompt: &str, heading: &str) -> String {
    let start = prompt.find(heading).expect("prompt section") + heading.len();
    let rest = &prompt[start..];
    let end = rest.find("\n# ").unwrap_or(rest.len());
    rest[..end].trim().to_owned()
}
