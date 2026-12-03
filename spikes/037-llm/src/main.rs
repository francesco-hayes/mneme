//! Issue 037, part 1: can whisper.cpp (through whisper-rs) and llama.cpp
//! (through llama-cpp-2) live in one process, each with its own ggml?
//!
//! Usage: spike-037-llm <whisper model> <speech wav> <gguf model>
//!
//! Runs Whisper, then the LLM, then Whisper again (so each sees the other's
//! ggml state), drops everything and exits. Prints what each one produced and
//! how long it took.

use std::io::Write;
use std::num::NonZeroU32;
use std::time::Instant;

use llama_cpp_2::context::params::LlamaContextParams;
use llama_cpp_2::llama_backend::LlamaBackend;
use llama_cpp_2::llama_batch::LlamaBatch;
use llama_cpp_2::model::params::LlamaModelParams;
use llama_cpp_2::model::{LlamaChatMessage, LlamaModel};
use llama_cpp_2::sampling::LlamaSampler;
use whisper_rs::{FullParams, SamplingStrategy, WhisperContext, WhisperContextParameters};

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let [_, whisper_path, wav_path, gguf_path] = args.as_slice() else {
        eprintln!("usage: spike-037-llm <whisper model> <speech wav> <gguf model>");
        std::process::exit(2);
    };
    let quiet = std::env::var_os("SPIKE_VERBOSE").is_none();
    if quiet {
        whisper_rs::install_logging_hooks();
    }

    println!("whisper.cpp {}", whisper_rs::WHISPER_CPP_VERSION);
    println!("whisper system info: {}", whisper_rs::print_system_info());

    let samples = read_wav(wav_path);
    let whisper = {
        let t = Instant::now();
        let mut p = WhisperContextParameters::default();
        p.use_gpu(true);
        let ctx = WhisperContext::new_with_params(whisper_path, p).expect("whisper load");
        println!("[whisper] loaded in {:?}", t.elapsed());
        ctx
    };
    transcribe(&whisper, &samples, "whisper 1");

    {
        let mut backend = LlamaBackend::init().expect("llama backend");
        if quiet {
            backend.void_logs();
        }
        let t = Instant::now();
        let params = LlamaModelParams::default().with_n_gpu_layers(1000);
        let model = LlamaModel::load_from_file(&backend, gguf_path, &params).expect("llama load");
        println!("[llama] loaded in {:?}, trained context {}", t.elapsed(), model.n_ctx_train());
        generate(&backend, &model, "llama 1");

        // Whisper again while the LLM is still loaded: both ggml copies live.
        transcribe(&whisper, &samples, "whisper 2 (llama loaded)");
        generate(&backend, &model, "llama 2 (after whisper)");
        println!("[llama] dropping model and backend");
    }

    transcribe(&whisper, &samples, "whisper 3 (llama dropped)");
    drop(whisper);
    println!("[done] everything dropped, exiting");
}

fn read_wav(path: &str) -> Vec<f32> {
    let mut reader = hound::WavReader::open(path).expect("open wav");
    let spec = reader.spec();
    assert_eq!((spec.channels, spec.sample_rate), (1, 16_000), "need 16 kHz mono");
    reader
        .samples::<i16>()
        .map(|s| f32::from(s.expect("wav sample")) / 32768.0)
        .collect()
}

fn transcribe(ctx: &WhisperContext, samples: &[f32], label: &str) {
    let t = Instant::now();
    let mut state = ctx.create_state().expect("whisper state");
    let mut params = FullParams::new(SamplingStrategy::Greedy { best_of: 1 });
    params.set_print_progress(false);
    params.set_print_realtime(false);
    params.set_print_timestamps(false);
    params.set_print_special(false);
    state.full(params, samples).expect("whisper full");
    let text: String = state
        .as_iter()
        .map(|s| s.to_str_lossy().map(|c| c.into_owned()).unwrap_or_default())
        .collect();
    println!("[{label}] {:?} in {:?}", text.trim(), t.elapsed());
}

fn generate(backend: &LlamaBackend, model: &LlamaModel, label: &str) {
    let t = Instant::now();
    let ctx_params = LlamaContextParams::default().with_n_ctx(NonZeroU32::new(4096));
    let mut ctx = model.new_context(backend, ctx_params).expect("llama context");

    let chat = [
        LlamaChatMessage::new("system".into(), "Answer in one short sentence.".into()).unwrap(),
        LlamaChatMessage::new(
            "user".into(),
            "Turn this note into an action item: ask Ana about the API".into(),
        )
        .unwrap(),
    ];
    let prompt = match model.chat_template(None) {
        Ok(tmpl) => model.apply_chat_template(&tmpl, &chat, true).expect("chat template"),
        Err(_) => "Turn this note into an action item: ask Ana about the API\n".to_owned(),
    };
    let vocab = model.vocab();
    let tokens = vocab.tokenize(prompt.as_bytes(), true, true);

    let mut batch = LlamaBatch::new(tokens.len().max(512), 1);
    let last = tokens.len() - 1;
    for (i, tok) in tokens.iter().enumerate() {
        batch.add(*tok, i as i32, &[0], i == last).expect("batch add");
    }
    ctx.decode(&mut batch).expect("decode prompt");
    let first_token_at = t.elapsed();

    let mut sampler = LlamaSampler::greedy();
    let mut pos = tokens.len() as i32;
    let mut out = Vec::new();
    let mut n = 0;
    for _ in 0..64 {
        let tok = sampler.sample(&ctx, batch.n_tokens() - 1);
        sampler.accept(tok);
        if vocab.is_eog(tok) {
            break;
        }
        out.extend(vocab.token_to_piece(tok, false, None));
        n += 1;
        batch.clear();
        batch.add(tok, pos, &[0], true).expect("batch add");
        pos += 1;
        ctx.decode(&mut batch).expect("decode");
    }
    let total = t.elapsed();
    let text = String::from_utf8_lossy(&out);
    println!(
        "[{label}] {:?} ({} prompt tokens, {n} new, prompt {:?}, total {:?})",
        text.trim(),
        tokens.len(),
        first_token_at,
        total
    );
    std::io::stdout().flush().ok();
}
