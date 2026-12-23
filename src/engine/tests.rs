use super::*;
use std::sync::mpsc::channel;

fn params() -> Params {
    Params::new(&Settings::default(), "/models".into(), false)
}

fn args(p: &Params, pass: Pass) -> String {
    p.args(Path::new("in.png"), Path::new("out.png"), pass)
        .join(OsStr::new(" "))
        .into_string()
        .unwrap()
}

#[test]
fn arguments_match_upscayl() {
    let mut p = params();
    assert_eq!(
        args(&p, Pass::Final),
        "-i in.png -o out.png -n upscayl-standard-4x -f png -c 0 -m /models"
    );
    p.scale = 2;
    p.tile_size = 64;
    p.gpu_id = "0".into();
    p.tta = true;
    assert_eq!(
        args(&p, Pass::Final),
        "-i in.png -o out.png -s 2 -n upscayl-standard-4x -g 0 -t 64 -f png -c 0 -x -m /models"
    );
    // A custom width replaces the scale, and only applies to the final pass.
    p.custom_width = 1000;
    assert!(args(&p, Pass::Final).contains(" -w 1000 "));
    assert!(!args(&p, Pass::Final).contains(" -s "));
    assert!(!args(&p, Pass::Intermediate).contains(" -w "));
}

#[test]
fn output_names_and_sizes() {
    let mut p = params();
    let name = |p: &Params| p.single_output(Path::new("/a/cat.v2.jpg"), Path::new("/o"));
    assert_eq!(
        name(&p),
        Path::new("/o/cat.v2_upscayl_4x_upscayl-standard-4x.png")
    );
    assert_eq!(p.output_size((10, 20)), (40, 80));
    p.double = true;
    assert_eq!(p.output_size((10, 20)), (160, 320));
    p.custom_width = 100;
    assert_eq!(p.output_size((10, 20)), (100, 200));
    assert_eq!(
        name(&p),
        Path::new("/o/cat.v2_upscayl_double_100px_upscayl-standard-4x.png")
    );
}

#[test]
fn batch_outputs_never_collide() {
    let inputs = ["a.jpg", "a.jpg.webp", "a.png", "A.webp"].map(|n| Path::new("/i").join(n));
    let items = params().batch_items(&inputs, Path::new("/o"));
    let names: HashSet<_> = items
        .iter()
        .map(|(_, o)| o.to_string_lossy().to_lowercase())
        .collect();
    assert_eq!(names.len(), inputs.len(), "{items:?}");
}

#[test]
fn custom_models_need_both_files() {
    let t = tempfile::tempdir().unwrap();
    for f in ["a.param", "a.bin", "b.param", "c.bin"] {
        fs::write(t.path().join(f), "").unwrap();
    }
    assert_eq!(list_models(t.path()), ["a"]);
}

/// Runs a job against a shell script that stands in for the engine.
#[cfg(unix)]
fn run_fake(script: &str, dir: &Path, p: Params, n: usize, stop: bool) -> Outcome {
    use std::os::unix::fs::PermissionsExt;
    let bin = dir.join("engine.sh");
    fs::write(&bin, format!("#!/bin/sh\n{script}")).unwrap();
    fs::set_permissions(&bin, fs::Permissions::from_mode(0o755)).unwrap();
    let items = (0..n)
        .map(|i| {
            let input = dir.join(format!("{i}.png"));
            image::RgbImage::new(4, 4).save(&input).unwrap();
            (input, dir.join(format!("out{i}.png")))
        })
        .collect();
    let job = Job {
        engine: Engine {
            bin,
            models: dir.into(),
        },
        params: p,
        items,
    };
    let (tx, rx) = channel();
    let (ctl, handle) = spawn(job, tx, |e| e);
    let mut result = None;
    for e in rx {
        match e {
            Event::Log(l) if stop && l == "ready" => ctl.stop(),
            Event::Finished(o) => result = Some(o),
            _ => {}
        }
    }
    handle.join().unwrap();
    let leftovers: Vec<_> = fs::read_dir(dir)
        .unwrap()
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().starts_with(".upscayl-"))
        .collect();
    assert!(leftovers.is_empty(), "{leftovers:?}");
    result.unwrap()
}

#[cfg(unix)]
#[test]
fn success_failure_skip_and_stop() {
    let ok = "echo 50.00% >&2; echo data > \"$4\"; echo 'Upscayled Successfully!' >&2";
    let t = tempfile::tempdir().unwrap();
    let o = run_fake(ok, t.path(), params(), 2, false);
    assert_eq!((o.done.len(), o.failed.len()), (2, 0));

    // Existing results are kept unless overwriting is on.
    let o = run_fake(ok, t.path(), params(), 2, false);
    assert_eq!((o.done.len(), o.skipped.len()), (0, 2));

    // Exit status 0 plus "Successfully" is still a failure after an error line,
    // and the earlier good result survives it.
    let bad =
        "echo 'fopen x.param failed' >&2; echo junk > \"$4\"; echo 'Upscayled Successfully!' >&2";
    let mut p = params();
    p.overwrite = true;
    let o = run_fake(bad, t.path(), p.clone(), 2, false);
    assert_eq!(
        (o.done.len(), o.failed.len()),
        (0, 1),
        "config errors end the batch"
    );
    assert_eq!(
        fs::read_to_string(t.path().join("out0.png")).unwrap(),
        "data\n"
    );

    // One bad image does not end the batch.
    let one = format!("case \"$2\" in */0.png) echo 'Error: bad' >&2;; *) {ok};; esac");
    let o = run_fake(&one, t.path(), p.clone(), 3, false);
    assert_eq!((o.done.len(), o.failed.len()), (2, 1));

    // Neither does a GPU fault, although its message mentions settings.
    let fault = one.replace("Error: bad", "vkWaitForFences failed -4");
    let o = run_fake(&fault, t.path(), p.clone(), 3, false);
    assert_eq!((o.done.len(), o.failed.len()), (2, 1));

    let slow = "echo part > \"$4\"; echo ready >&2; exec sleep 30";
    let o = run_fake(slow, t.path(), p, 2, true);
    assert!(o.stopped && o.done.is_empty() && o.failed.is_empty());
    assert!(o.elapsed < Duration::from_secs(5));
}

#[test]
fn oversized_webp_is_refused_before_running() {
    let t = tempfile::tempdir().unwrap();
    let input = t.path().join("wide.png");
    image::RgbImage::new(5000, 2).save(&input).unwrap();
    let mut p = params();
    p.format = Format::Webp;
    let job = Job {
        engine: Engine {
            bin: "/nonexistent".into(),
            models: t.path().into(),
        },
        params: p,
        items: vec![],
    };
    let e = job
        .run_item(
            0,
            &input,
            &t.path().join("o.webp"),
            &Control::default(),
            &|_| {},
        )
        .unwrap_err();
    assert!(e.contains("20000x8") && e.contains("16383"), "{e}");
}
