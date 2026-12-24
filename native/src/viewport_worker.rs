//! `r-interface viewport-worker`: this program as the worker viewports.rs starts where no other is found

/// `r-interface viewport-worker [--offline]`: r-object's worker (`r-object viewport-worker`) run by the r-object this program is
/// built with, on r-object's own caches beside r-interface's
pub fn serve_cli(args: &[String]) -> i32 {
    let offline = match args.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        [] => false,
        ["--offline"] => true,
        ["--help"] => {
            println!("usage: r-interface viewport-worker [--offline]\nDraws ViewportFrames for r-interface: one JSON request a line on stdin, one JSON reply a line on stdout.");
            return 0;
        }
        _ => {
            eprintln!("usage: r-interface viewport-worker [--offline]");
            return 64;
        }
    };
    match r_object::viewport::serve(crate::backdrop::r_object_assets(&crate::engine::default_repo(), offline), &mut ()) {
        Ok(()) => 0,
        Err(error) => {
            eprintln!("r-interface viewport-worker: {error:#}");
            1
        }
    }
}
