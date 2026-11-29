use std::rc::Rc;

use axlauncher_content_catalog::modrinth::Catalog;
use axlauncher_worker::{
    modrinth::{Command, Reply},
    serve,
};

#[allow(
    unsafe_code,
    reason = "The launcher resolves a fixed versioned C ABI export."
)]
#[unsafe(no_mangle)]
pub extern "C" fn axlauncher_modrinth_v1() -> i32 {
    let catalog = Rc::new(Catalog::public());
    serve(move |Command::V1(operation), reply, cancel| {
        let catalog = Rc::clone(&catalog);
        async move {
            tokio::select! {
                biased;
                () = cancel.cancelled() => Err("The Modrinth request was cancelled.".into()),
                response = catalog.lookup(operation) => {
                    let (cooldown, result) = response.into_parts();
                    reply.send(Reply::new(cooldown, result))
                }
            }
        }
    })
}
