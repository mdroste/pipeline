use super::super::gguf::tests::{chat_model, image_reader};
use super::*;
use serde_json::json;

fn write(path: PathBuf, bytes: impl AsRef<[u8]>) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, bytes).unwrap();
}

fn names(found: &[Found]) -> Vec<&str> {
    found.iter().map(|found| found.name.as_str()).collect()
}

#[test]
fn lm_studio_models_are_listed_once_without_their_helpers() {
    let root = tempfile::tempdir().unwrap();
    let models = root.path();
    let muse = models.join("lmstudio-community/Muse-30B-GGUF");
    write(muse.join("Muse-30B-Q4.gguf"), chat_model("Muse"));
    write(muse.join("mmproj-Muse-30B.gguf"), image_reader());
    let two = models.join("unsloth/Two-Versions-GGUF");
    write(two.join("Two-Q4.gguf"), chat_model("Two Q4"));
    write(two.join("Two-Q8.gguf"), chat_model("Two Q8"));
    // One split in three, and one with a part missing.
    let split = models.join("big/Split-GGUF");
    write(
        split.join("Split-Q4-00001-of-00003.gguf"),
        chat_model("Split"),
    );
    write(split.join("Split-Q4-00002-of-00003.gguf"), vec![0; 1000]);
    write(split.join("Split-Q4-00003-of-00003.gguf"), vec![0; 500]);
    let partial = models.join("big/Partial-GGUF");
    write(partial.join("P-00001-of-00002.gguf"), chat_model("Partial"));
    write(partial.join("P-00002-of-00002.gguf.part"), "");
    write(models.join("big/Broken-GGUF/Broken.gguf"), "not a model");
    let found = lm_studio::scan(models);
    assert_eq!(names(&found), ["Split", "Muse-30B", "Two-Q4", "Two-Q8"]);
    let whole = chat_model("Split").len() as u64;
    assert_eq!(found[0].facts.bytes, Some(whole + 1500));
    let muse = &found[1].facts;
    assert_eq!((muse.tools, muse.images), (Some(true), Some(true)));
    assert_eq!(muse.longest, Some(40_960));
    assert_eq!(muse.parameters.as_deref(), Some("0.6B"));
    assert_eq!(found[2].facts.images, Some(false));
}

#[test]
fn an_mlx_folder_needs_a_chat_template() {
    let root = tempfile::tempdir().unwrap();
    let models = root.path().join("mlx-community");
    let about = json!({"text_config":{"max_position_embeddings":131072},"vision_config":{}});
    let inline = json!({"chat_template":"{{ tools }}"}).to_string();
    write(models.join("Eyes-4bit/config.json"), about.to_string());
    write(
        models.join("Eyes-4bit/model-00001-of-00002.safetensors"),
        [0; 700],
    );
    write(
        models.join("Eyes-4bit/model-00002-of-00002.safetensors"),
        [0; 300],
    );
    write(models.join("Eyes-4bit/tokenizer_config.json"), inline);
    write(
        models.join("Plain-4bit/config.json"),
        json!({"max_position_embeddings":8192}).to_string(),
    );
    write(models.join("Plain-4bit/model.safetensors"), [0; 10]);
    write(
        models.join("Plain-4bit/chat_template.jinja"),
        "{{ messages }}",
    );
    // LM Studio's draft helper for Muse looks like this.
    write(
        models.join("Muse-assistant/config.json"),
        json!({"is_causal":false}).to_string(),
    );
    write(models.join("Muse-assistant/model.safetensors"), [0; 10]);
    let found = lm_studio::scan(root.path());
    assert_eq!(names(&found), ["Eyes-4bit", "Plain-4bit"]);
    let eyes = &found[0].facts;
    assert_eq!((eyes.tools, eyes.images), (Some(true), Some(true)));
    assert_eq!((eyes.bytes, eyes.longest), (Some(1000), Some(131_072)));
    assert_eq!(found[1].facts.tools, Some(false));
}

/// Puts a model in an Ollama folder as `ollama pull` does.
fn pull(root: &Path, name: &str, about: Value, layers: &[(&str, Vec<u8>)]) {
    let keep = |bytes: &[u8]| {
        let number = crate::sha256::hex(bytes);
        write(root.join(format!("blobs/sha256-{number}")), bytes);
        json!({"digest": format!("sha256:{number}"), "size": bytes.len()})
    };
    let config = keep(about.to_string().as_bytes());
    let layers: Vec<Value> = layers
        .iter()
        .map(|(kind, bytes)| {
            let mut layer = keep(bytes);
            layer["mediaType"] = json!(format!("application/vnd.ollama.image.{kind}"));
            layer
        })
        .collect();
    let list = json!({"config": config, "layers": layers});
    write(root.join("manifests").join(name), list.to_string());
}

#[test]
fn ollama_models_have_the_names_ollama_uses() {
    let root = tempfile::tempdir().unwrap();
    let root = root.path();
    let own = "registry.ollama.ai/library";
    let about = json!({"model_type":"36.0B","model_family":"qwen35moe"});
    let model = chat_model("Qwen");
    let eyes = [("model", model.clone()), ("projector", image_reader())];
    pull(root, &format!("{own}/qwen3.6/latest"), about, &eyes);
    let template = [
        ("model", chat_model("B")),
        ("template", b"{{ .Messages }}".to_vec()),
    ];
    pull(
        root,
        "registry.ollama.ai/someone/base/7b",
        json!({}),
        &template,
    );
    pull(
        root,
        "hf.co/unsloth/Toy-GGUF/Q8_0",
        json!({}),
        &[("model", chat_model("C"))],
    );
    let cloud = json!({"remote_host":"https://ollama.com:443"});
    pull(root, &format!("{own}/big/cloud"), cloud, &[]);
    write(root.join(format!("manifests/{own}/broken/latest")), "{");
    let outside = json!({"config":{"digest":"sha256:../../../etc/passwd"},"layers":[]});
    write(
        root.join(format!("manifests/{own}/outside/latest")),
        outside.to_string(),
    );
    let found = ollama::scan(root);
    assert_eq!(
        names(&found),
        [
            "hf.co/unsloth/Toy-GGUF:Q8_0",
            "big:cloud",
            "outside:latest",
            "qwen3.6:latest",
            "someone/base:7b"
        ]
    );
    assert_eq!(
        found[1].facts.elsewhere.as_deref(),
        Some("https://ollama.com:443")
    );
    let qwen = &found[3].facts;
    assert_eq!((qwen.tools, qwen.images), (Some(true), Some(true)));
    assert_eq!(qwen.parameters.as_deref(), Some("36.0B"));
    assert!(qwen.bytes.unwrap() > model.len() as u64);
    // What a stopped server doesn't confirm stays unknown.
    assert_eq!(found[4].facts.images, None);
}

#[cfg(unix)]
#[test]
fn the_shared_folder_lists_each_file_once_and_never_what_an_app_has() {
    use std::os::unix::fs::symlink;
    let root = tempfile::tempdir().unwrap();
    let toy = root.path().join("models--Qwen--Toy-GGUF");
    write(toy.join("blobs/aaa"), chat_model("Toy"));
    for version in ["111", "222"] {
        let version = toy.join("snapshots").join(version);
        fs::create_dir_all(&version).unwrap();
        symlink("../../blobs/aaa", version.join("Toy-Q8_0.gguf")).unwrap();
    }
    let raw = root.path().join("models--PaddlePaddle--Layout/snapshots/1");
    write(raw.join("model.safetensors"), [0; 10]);
    write(raw.join("config.json"), "{}");
    // Not a file: opening it would wait forever.
    let pipe = toy.join("snapshots/111/pipe.gguf");
    let pipe = std::ffi::CString::new(pipe.to_str().unwrap()).unwrap();
    assert_eq!(unsafe { libc::mkfifo(pipe.as_ptr(), 0o600) }, 0);
    let selected = toy.join("snapshots/222/Toy-Q8_0.gguf");
    let found = hugging_face::scan(root.path(), &HashSet::from([selected.clone()]));
    assert_eq!(found[0].file.as_ref(), Some(&selected));
    assert_eq!(names(&found), ["Toy"]);
    let studio = tempfile::tempdir().unwrap();
    let copy = studio.path().join("Qwen/Toy-GGUF/Toy-Q8_0.gguf");
    write(copy, chat_model("Toy"));
    let same = lm_studio::scan(studio.path());
    assert_eq!(same[0].fingerprints, found[0].fingerprints);
}

#[cfg(unix)]
#[test]
fn a_folder_that_links_to_itself_is_read_once() {
    let root = tempfile::tempdir().unwrap();
    let model = root.path().join("a/Model-GGUF");
    write(model.join("m.gguf"), chat_model("m"));
    std::os::unix::fs::symlink(root.path(), model.join("again")).unwrap();
    assert_eq!(names(&lm_studio::scan(root.path())), ["Model"]);
}

#[test]
fn a_part_is_known_by_its_numbers() {
    assert_eq!(part("Big-Q4-00002-of-00005"), Some(("Big-Q4", 2, 5)));
    for whole in ["Big-Q4", "one-of-two", "m-2-of-5"] {
        assert_eq!(part(whole), None);
    }
    assert_eq!(short("Toy-GGUF"), "Toy");
    assert_eq!(short("Toy-gguf"), "Toy");
    assert_eq!(short("Töy"), "Töy");
}

/// Reads this computer's own folders and prints what it finds. Run it by hand:
/// it reads headers only and starts nothing.
#[test]
#[ignore]
fn this_computer() {
    let started = std::time::Instant::now();
    let apps: Vec<Found> = LocalApp::ALL.into_iter().flat_map(app).collect();
    println!("{apps:#?}\n{:#?}", hugging_face(&apps));
    println!("{:?}", started.elapsed());
}
