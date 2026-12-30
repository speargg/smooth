//! Native entry points for the Windows Video Shrink engine, derived from
//! KingMrock/video-shrink 1.1.2. The WinUtil UI owns the queue and job lifetime.
pub mod encode;
mod mf;
mod mp4;
#[cfg(test)]
mod native_tests;
pub mod plan;
pub mod platform;
mod probe;
pub mod process;
pub mod setup;
pub mod smoke;
#[cfg(test)]
mod tests;
pub mod video;

use anyhow::{Context, Result};
use encode::{encode, output_dir, NeedsTools, Output, Progress};
use plan::{plan, Info, Options};
use process::Job;
use setup::Tools;
use std::{collections::HashMap, path::Path, sync::Mutex};
use video::Hardware;

#[derive(Default)]
pub struct Engine {
    tools: Mutex<Option<Tools>>,
    hardware: Mutex<HashMap<String, Option<Hardware>>>,
}

impl Engine {
    pub fn install(&self) -> Result<()> {
        let tools = setup::install(&setup::cache()?)?;
        *self.tools.lock().unwrap() = Some(tools);
        self.hardware.lock().unwrap().clear();
        Ok(())
    }

    pub fn resolve(&self) -> Option<Tools> {
        let mut tools = self.tools.lock().unwrap();
        if tools.is_none() {
            *tools = setup::resolve(None);
        }
        tools.clone()
    }

    pub fn read(&self, file: &Path, job: &Job) -> Result<Info> {
        mp4::probe(file).or_else(|_| self.resolve().context(NeedsTools)?.probe(file, job))
    }

    pub fn hardware(&self, tools: &Tools, codec: &str, job: &Job) -> Option<Hardware> {
        let mut cache = self.hardware.lock().unwrap();
        if let Some(found) = cache.get(codec) {
            return *found;
        }
        let found = video::detect(tools, codec, job);
        if !job.cancelled() {
            cache.insert(codec.into(), found);
        }
        found
    }

    pub fn shrink(&self, info: &Info, opts: &Options, job: &Job, report: impl FnMut(Progress)) -> Result<Output> {
        let p = plan(info, opts);
        let dir = output_dir(&info.file)?;
        let tools = if p.copy { self.tools.lock().unwrap().clone() } else { self.resolve() };
        let mut report = report;
        if tools.is_none() {
            let result = encode(None, info, opts, &dir, job, None, &mut report);
            if !p.copy || !result.as_ref().is_err_and(|e| e.is::<NeedsTools>()) {
                return result;
            }
        }
        let tools = tools.or_else(|| self.resolve()).context(NeedsTools)?;
        let source = if p.copy { info.clone() } else { tools.probe(&info.file, job)? };
        let hw = if opts.gpu && !p.copy && p.codec != "gif" { self.hardware(&tools, p.codec, job) } else { None };
        encode(&tools, &source, opts, &dir, job, hw, report)
    }
}
