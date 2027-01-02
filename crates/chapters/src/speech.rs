use std::fs;
use std::path::Path;

use ort::session::{Session, SessionInputValue};
use ort::value::{DynValue, Tensor};
use serde_json::Value;
use shelfmark_reflow::start;

use crate::mel::{BANDS, FRAMES, Mel};
use crate::{Error, Result, files};

const END: usize = 50257;
const START: i64 = 50258;
const LANGUAGES: std::ops::Range<usize> = 50259..50358;
const TRANSCRIBE: i64 = 50359;
const TIMES: usize = 50364;
const TICK_MS: u64 = 20;
const LATEST: usize = TIMES + 50;
const LONGEST: usize = 200;
const HEAD: usize = 64;
const MOST_THREADS: usize = 8;

#[derive(Clone, Debug, PartialEq)]
pub struct Piece {
    pub start_ms: u64,
    pub end_ms: u64,
    pub text: String,
}

pub struct Speech {
    encoder: Session,
    decoder: Session,
    layers: usize,
    heads: usize,
    words: Vec<Vec<u8>>,
    mel: Mel,
    language: Option<i64>,
}

fn byte(c: char) -> Option<u8> {
    let plain = |b: u32| matches!(b, 0x21..=0x7e | 0xa1..=0xac | 0xae..=0xff);
    let code = c as u32;
    match code {
        _ if plain(code) => Some(code as u8),
        256.. => (0..256).filter(|b| !plain(*b)).nth(code as usize - 256).map(|b| b as u8),
        _ => None,
    }
}

fn vocabulary(path: &Path) -> Result<Vec<Vec<u8>>> {
    let damaged = || Error::Model(files::WORDS.to_string());
    let data: Value = serde_json::from_slice(&fs::read(path)?).map_err(|_| damaged())?;
    let mut words = vec![Vec::new(); END];
    for (word, id) in data.as_object().ok_or_else(damaged)? {
        if let Some(to) = id.as_u64().and_then(|id| words.get_mut(id as usize)) {
            *to = word.chars().filter_map(byte).collect();
        }
    }
    Ok(words)
}

fn best(scores: &[f32], among: std::ops::Range<usize>) -> (usize, f32) {
    let within = scores[among.clone()].iter().copied().enumerate();
    let found = within.max_by(|a, b| a.1.total_cmp(&b.1));
    found.map_or((among.start, f32::MIN), |(at, score)| (among.start + at, score))
}

fn mass(scores: &[f32], top: f32) -> f32 {
    let sum: f32 = scores.iter().map(|score| (score - top).exp()).sum();
    top + sum.ln()
}

fn next(scores: &[f32], said: &[usize]) -> usize {
    let is_time = |n: Option<&usize>| n.is_some_and(|token| *token >= TIMES);
    let last = is_time(said.last());
    let paired = said.len() < 2 || is_time(said.get(said.len() - 2));
    let end = scores.len();
    let from = said.iter().rev().find(|token| **token >= TIMES);
    let from = from.map_or(TIMES, |time| if last && !paired { *time } else { time + 1 });
    if said.is_empty() {
        return best(scores, TIMES..LATEST).0;
    }
    if last && !paired {
        let (time, time_score) = best(scores, from.min(end - 1)..end);
        return if scores[END] > time_score { END } else { time };
    }
    let (word, word_score) = best(scores, 0..END + 1);
    if last || from >= end {
        return word;
    }
    let (time, time_score) = best(scores, from..end);
    match mass(&scores[from..], time_score) > word_score {
        true => time,
        false => word,
    }
}

impl Speech {
    pub fn load(runtime: &Path, models: &Path) -> Result<Speech> {
        let environment = start(runtime)?;
        let threads = std::thread::available_parallelism().map_or(1, usize::from);
        let open = |name: &str| -> Result<Session> {
            let builder = Session::builder(&environment)?.with_intra_threads(threads.min(MOST_THREADS));
            let mut builder = builder.map_err(ort::Error::from)?;
            Ok(builder.commit_from_file(models.join(name))?)
        };
        let decoder = open(files::DECODER)?;
        let named = |end: &str| decoder.inputs().iter().filter(|input| input.name().ends_with(end)).count();
        let layers = named(".decoder.key");
        let width = decoder.inputs().iter().find(|input| input.name() == "encoder_hidden_states");
        let width = width.and_then(|input| input.dtype().tensor_shape()?.last().copied());
        let width = width.filter(|width| *width > 0);
        let width = width.ok_or_else(|| Error::Model(files::DECODER.to_string()))?;
        Ok(Speech {
            encoder: open(files::ENCODER)?,
            layers,
            heads: width as usize / HEAD,
            decoder,
            words: vocabulary(&models.join(files::WORDS))?,
            mel: Mel::new(),
            language: None,
        })
    }

    pub fn hear(&mut self, samples: &[f32]) -> Result<Vec<Piece>> {
        let mel = Tensor::from_array(([1, BANDS, FRAMES], self.mel.of(samples)))?;
        let sound = {
            let mut out = self.encoder.run(ort::inputs!["input_features" => mel])?;
            out.remove("last_hidden_state")
        };
        let sound = sound.ok_or_else(|| Error::Model(files::ENCODER.to_string()))?;
        let language = match self.language {
            Some(language) => language,
            None => {
                let (scores, _) = self.step(&sound, &[START], None)?;
                let language = best(&scores, LANGUAGES).0 as i64;
                *self.language.insert(language)
            }
        };
        let mut said: Vec<usize> = Vec::new();
        let (mut scores, mut memory) = self.step(&sound, &[START, language, TRANSCRIBE], None)?;
        while said.len() < LONGEST {
            let token = next(&scores, &said);
            if token == END {
                break;
            }
            said.push(token);
            (scores, memory) = self.step(&sound, &[token as i64], Some(memory))?;
        }
        let end = (samples.len() * 1000 / crate::mel::RATE) as u64;
        Ok(self.pieces(&said, end))
    }

    fn step(
        &mut self,
        sound: &DynValue,
        tokens: &[i64],
        memory: Option<Vec<DynValue>>,
    ) -> Result<(Vec<f32>, Vec<DynValue>)> {
        let cached = memory.is_some();
        let memory = match memory {
            Some(memory) => memory,
            None => (0..self.layers * 4)
                .map(|_| {
                    let empty = Tensor::from_array(([1, self.heads, 0, HEAD], Vec::<f32>::new()));
                    empty.map(Tensor::into_dyn)
                })
                .collect::<ort::Result<_>>()?,
        };
        let names = |from: &'static str| {
            let parts = ["decoder.key", "decoder.value", "encoder.key", "encoder.value"];
            (0..self.layers).flat_map(move |layer| parts.map(|part| format!("{from}.{layer}.{part}")))
        };
        let mut inputs: Vec<(String, SessionInputValue)> = vec![
            ("input_ids".into(), Tensor::from_array(([1, tokens.len()], tokens.to_vec()))?.into()),
            ("encoder_hidden_states".into(), sound.into()),
            ("use_cache_branch".into(), Tensor::from_array(([1], vec![cached]))?.into()),
        ];
        let given = names("past_key_values").zip(&memory);
        inputs.extend(given.map(|(name, value)| (name, value.into())));
        let kept: Vec<String> = names("present").collect();
        let mut out = self.decoder.run(inputs)?;
        let damaged = || Error::Model(files::DECODER.to_string());
        let logits = out.remove("logits").ok_or_else(damaged)?;
        let (_, all) = logits.try_extract_tensor::<f32>()?;
        let scores = all[all.len() - all.len() / tokens.len()..].to_vec();
        let mut fresh: Vec<Option<DynValue>> = kept.iter().map(|name| out.remove(name)).collect();
        drop(out);
        if cached {
            for (at, old) in memory.into_iter().enumerate() {
                if at % 4 > 1 {
                    fresh[at] = Some(old);
                }
            }
        }
        let fresh: Option<Vec<DynValue>> = fresh.into_iter().collect();
        Ok((scores, fresh.ok_or_else(damaged)?))
    }

    fn pieces(&self, said: &[usize], end: u64) -> Vec<Piece> {
        let mut pieces: Vec<Piece> = Vec::new();
        let mut from = 0;
        let mut bytes: Vec<u8> = Vec::new();
        let mut close = |bytes: &mut Vec<u8>, start_ms: u64, end_ms: u64| {
            let text = String::from_utf8_lossy(bytes).trim().to_string();
            bytes.clear();
            if !text.is_empty() {
                pieces.push(Piece {
                    start_ms,
                    end_ms,
                    text,
                });
            }
        };
        for &token in said {
            if token >= TIMES {
                let at = ((token - TIMES) as u64 * TICK_MS).min(end);
                close(&mut bytes, from, at);
                from = at;
            } else {
                bytes.extend_from_slice(&self.words[token.min(END - 1)]);
            }
        }
        close(&mut bytes, from, end);
        pieces
    }
}
