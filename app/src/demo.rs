//! Lectura de demos con demoparser (crate `parser`, MIT, LaihoE): eventos y propiedades por tick.
use ahash::AHashMap;
use parser::first_pass::parser_settings::{rm_user_friendly_names, ParserInputs};
use parser::parse_demo::{Parser, ParsingMode};
use parser::second_pass::parser_settings::create_huffman_lookup_table;
use parser::second_pass::variants::{VarVec, Variant};

pub struct Ev {
    pub tick: i32,
    pub f: AHashMap<String, Variant>,
}

impl Ev {
    pub fn s(&self, k: &str) -> String {
        match self.f.get(k) {
            Some(Variant::String(s)) => s.clone(),
            Some(Variant::U64(x)) => x.to_string(),
            Some(Variant::I32(x)) => x.to_string(),
            Some(Variant::U32(x)) => x.to_string(),
            _ => String::new(),
        }
    }
    pub fn sid(&self, k: &str) -> u64 {
        match self.f.get(k) {
            Some(Variant::String(s)) => s.parse().unwrap_or(0),
            Some(Variant::U64(x)) => *x,
            _ => 0,
        }
    }
    pub fn n(&self, k: &str) -> f64 {
        match self.f.get(k) {
            Some(Variant::F32(x)) => *x as f64,
            Some(Variant::I32(x)) => *x as f64,
            Some(Variant::U32(x)) => *x as f64,
            Some(Variant::U64(x)) => *x as f64,
            Some(Variant::Bool(b)) => *b as i32 as f64,
            Some(Variant::String(s)) => s.parse().unwrap_or(f64::NAN),
            _ => f64::NAN,
        }
    }
    pub fn b(&self, k: &str) -> bool {
        match self.f.get(k) {
            Some(Variant::Bool(b)) => *b,
            Some(Variant::I32(x)) => *x != 0,
            _ => false,
        }
    }
}

fn inputs<'a>(huf: &'a Vec<(u8, u8)>, props: &[&str], ticks: Vec<i32>, events: Vec<String>) -> ParserInputs<'a> {
    let props: Vec<String> = props.iter().map(|s| s.to_string()).collect();
    let real = rm_user_friendly_names(&props).unwrap_or_default();
    let mut r2o = AHashMap::default();
    for (r, o) in real.iter().zip(&props) {
        r2o.insert(r.clone(), o.clone());
    }
    ParserInputs {
        real_name_to_og_name: r2o,
        wanted_players: vec![],
        wanted_player_props: real,
        wanted_other_props: vec![],
        wanted_prop_states: AHashMap::default(),
        wanted_ticks: ticks,
        wanted_events: events,
        parse_ents: true,
        parse_projectiles: false,
        parse_grenades: false,
        parse_weapons: false,
        vector_props_as_lists: false,
        only_header: false,
        only_convars: false,
        huffman_lookup_table: huf,
        order_by_steamid: false,
        list_props: false,
        fallback_bytes: None,
    }
}

pub struct Demo<'b> {
    bytes: &'b [u8],
    huf: Vec<(u8, u8)>,
}

/// columna de la tabla de ticks
pub enum Col {
    F(Vec<f64>),
    B(Vec<Option<bool>>),
    S(Vec<String>),
    U(Vec<u64>),
    LU(Vec<Vec<u64>>),
    LS(Vec<Vec<String>>),
}

pub struct Table {
    pub cols: AHashMap<String, Col>,
    pub n: usize,
}

impl Table {
    pub fn f(&self, k: &str) -> &[f64] {
        match self.cols.get(k) { Some(Col::F(v)) => v, _ => &[] }
    }
    pub fn b(&self, k: &str) -> &[Option<bool>] {
        match self.cols.get(k) { Some(Col::B(v)) => v, _ => &[] }
    }
    pub fn s(&self, k: &str) -> &[String] {
        match self.cols.get(k) { Some(Col::S(v)) => v, _ => &[] }
    }
    pub fn u(&self, k: &str) -> &[u64] {
        match self.cols.get(k) { Some(Col::U(v)) => v, _ => &[] }
    }
    pub fn lu(&self, k: &str) -> &[Vec<u64>] {
        match self.cols.get(k) { Some(Col::LU(v)) => v, _ => &[] }
    }
    pub fn ls(&self, k: &str) -> &[Vec<String>] {
        match self.cols.get(k) { Some(Col::LS(v)) => v, _ => &[] }
    }
}

fn col(v: &VarVec) -> Option<Col> {
    Some(match v {
        VarVec::F32(x) => Col::F(x.iter().map(|o| o.map(|y| y as f64).unwrap_or(f64::NAN)).collect()),
        VarVec::I32(x) => Col::F(x.iter().map(|o| o.map(|y| y as f64).unwrap_or(f64::NAN)).collect()),
        VarVec::U32(x) => Col::F(x.iter().map(|o| o.map(|y| y as f64).unwrap_or(f64::NAN)).collect()),
        VarVec::U64(x) => Col::U(x.iter().map(|o| o.unwrap_or(0)).collect()),
        VarVec::Bool(x) => Col::B(x.clone()),
        VarVec::String(x) => Col::S(x.iter().map(|o| o.clone().unwrap_or_default()).collect()),
        VarVec::StrDict(d) => Col::S(d.iter().map(|o| o.map(|s| s.to_string()).unwrap_or_default()).collect()),
        VarVec::U64Vec(x) => Col::LU(x.clone()),
        VarVec::StringVec(x) => Col::LS(x.clone()),
        _ => return None,
    })
}

impl<'b> Demo<'b> {
    pub fn new(bytes: &'b [u8]) -> Self {
        Demo { bytes, huf: create_huffman_lookup_table() }
    }

    pub fn header(&self) -> AHashMap<String, String> {
        let mut i = inputs(&self.huf, &[], vec![], vec![]);
        i.only_header = true;
        i.parse_ents = false;
        Parser::new(i, ParsingMode::Normal).parse_demo(self.bytes).ok().and_then(|o| o.header).unwrap_or_default()
    }

    pub fn events(&self, names: &[&str]) -> Result<AHashMap<String, Vec<Ev>>, String> {
        let i = inputs(&self.huf, &[], vec![], names.iter().map(|s| s.to_string()).collect());
        let out = Parser::new(i, ParsingMode::Normal).parse_demo(self.bytes).map_err(|e| format!("{e}"))?;
        let mut m: AHashMap<String, Vec<Ev>> = names.iter().map(|n| (n.to_string(), vec![])).collect();
        for e in out.game_events {
            let mut f = AHashMap::default();
            for x in e.fields {
                if let Some(d) = x.data {
                    f.insert(x.name, d);
                }
            }
            m.entry(e.name).or_default().push(Ev { tick: e.tick, f });
        }
        for v in m.values_mut() {
            v.sort_by_key(|e| e.tick);
        }
        Ok(m)
    }

    pub fn ticks(&self, props: &[&str], ticks: Vec<i32>) -> Result<Table, String> {
        let i = inputs(&self.huf, props, ticks, vec![]);
        let out = Parser::new(i, ParsingMode::Normal).parse_demo(self.bytes).map_err(|e| format!("{e}"))?;
        let mut cols = AHashMap::default();
        let mut n = 0;
        for pi in &out.prop_controller.prop_infos {
            if let Some(Some(d)) = out.df.get(&pi.id).map(|c| c.data.as_ref()) {
                if let Some(c) = col(d) {
                    n = n.max(match &c {
                        Col::F(v) => v.len(), Col::B(v) => v.len(), Col::S(v) => v.len(), Col::U(v) => v.len(),
                        Col::LU(v) => v.len(), Col::LS(v) => v.len(),
                    });
                    cols.insert(pi.prop_friendly_name.clone(), c);
                }
            }
        }
        Ok(Table { cols, n })
    }
}
