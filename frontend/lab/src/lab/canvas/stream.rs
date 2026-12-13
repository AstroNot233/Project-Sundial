use super::{
    Lab,
    tiles::{Update, Work},
};
use axlauncher_core::desktop::seed_map::{InvalidSlice, Marker, Region, Renderer};
use axlauncher_ui::{AppContext, Context};

impl Lab {
    fn next(&mut self, lane: usize) -> Option<Work> {
        let root = self.root.clone()?;
        let world = self.world?;
        self.tiles.next(lane, root, world)
    }

    pub(super) fn start_lane(&mut self, lane: usize, cx: &mut Context<'_, Self>) {
        let Some(work) = self.next(lane) else {
            return;
        };
        cx.spawn(async move |view, cx| Self::stream(view, cx, lane, work).await)
            .detach();
    }

    fn complete(
        &mut self,
        lane: usize,
        result: Result<Update, InvalidSlice>,
        cx: &mut Context<'_, Self>,
    ) -> Option<Work> {
        let (world, key) = self.tiles.finish(lane)?;
        if self.world == Some(world) && self.root.is_some() {
            self.accept(key, result, cx);
        }
        self.next(lane)
    }

    fn accept(
        &mut self,
        key: Region,
        result: Result<Update, InvalidSlice>,
        cx: &mut Context<'_, Self>,
    ) {
        match result {
            Ok(Update::Image(tile)) => {
                self.tiles.insert(key, tile, cx);
                self.request_sharp(cx);
                self.request_layouts(cx);
            }
            Ok(Update::Markers(markers)) => self.accept_markers(key, markers, cx),
            Err(error) => {
                self.tiles.stop();
                self.error = Some(error);
            }
        }
        cx.notify();
    }

    fn accept_markers(&mut self, key: Region, markers: Vec<Marker>, cx: &mut Context<'_, Self>) {
        if self.tiles.update_markers(key, markers, cx) {
            self.request_layouts(cx);
        }
    }

    async fn stream(
        view: axlauncher_ui::WeakEntity<Lab>,
        cx: &mut axlauncher_ui::AsyncApp,
        lane: usize,
        work: Work,
    ) {
        let mut renderer = None;
        let mut next = Some(work);
        while let Some(job) = next {
            let result = cx.background_spawn(job.run(lane, renderer.take())).await;
            let raster = Self::retain_renderer(result, &mut renderer);
            next = view
                .update(cx, |lab, cx| lab.complete(lane, raster, cx))
                .ok()
                .flatten();
        }
    }
    fn retain_renderer(
        result: Result<(Renderer, Update), InvalidSlice>,
        slot: &mut Option<Renderer>,
    ) -> Result<Update, InvalidSlice> {
        let (renderer, tile) = result?;
        *slot = Some(renderer);
        Ok(tile)
    }
}
