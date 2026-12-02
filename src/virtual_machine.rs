use std::cmp::min;
use std::collections::HashMap;

use crate::model;
use crate::stack::Stack;
use model::{create_natives, Mode, Nat, Token};
use model::Token::*;

mod evaluate_native;
mod pop;

pub struct DictEntry {
    symbol: usize,
    token: Token,
}

pub struct Included {
    pub source_index: usize,
    pub tokens: Vec<String>,
}

pub struct Options {
    pub optimize: bool,
    pub panic_report: bool,
}

pub struct VirtualMachine {
    pub options: Options,
    natives: HashMap<&'static str, Nat>,
    includeables: HashMap<String, String>,
    include_stack: Vec<Included>,
    pub index: usize,
    pub tokens: Vec<Token>,
    pub stack: Vec<Token>,
    pub ctrl: Vec<Token>,
    loops: Vec<Token>,
    syms: Vec<String>,
    strs: Vec<String>,
    dict: Vec<DictEntry>,
    vars: Vec<Token>,
    arrays: Vec<Vec<f64>>,
}

impl VirtualMachine {
    pub fn new(options: Options) -> Self {
        Self {
            options,
            natives: create_natives(),
            includeables: HashMap::new(),
            include_stack: Vec::new(),
            index: 0,
            tokens: Vec::new(),
            stack: Vec::new(),
            ctrl: Vec::new(),
            loops: Vec::new(),
            syms: Vec::new(),
            strs: Vec::new(),
            dict: Vec::new(),
            vars: Vec::new(),
            arrays: Vec::new(),
        }
    }

    pub fn register_file(&mut self, name: String, content: String) {
        self.includeables.insert(name.clone(), content);
    }

    fn current_source(&self) -> &Vec<String> {
        return &self.include_stack.last().unwrap().tokens;
    }

    fn src_pointer(&self) -> usize {
        return self.include_stack.last().unwrap().source_index;
    }

    fn move_src_pointer(&mut self) {
        let last = self.include_stack.len() - 1;
        let i = self.src_pointer();
        self.include_stack[last].source_index = i+1;
        if self.src_pointer() >= self.current_source().len() {
            self.include_stack.pop();
        }
    }

    pub fn include(&mut self, _: String, source: String) {
        let tokens: Vec<String> = source
            .split(char::is_whitespace)
            .filter(|s| !s.is_empty())
            .map(|s| s.to_string())
            .collect();
        if tokens.len() > 0 {
            self.include_stack.push(Included { source_index: 0, tokens });
        }
    }

    pub fn debug_step(&mut self) -> bool {
        if self.index < self.tokens.len() {
            let token = self.tokens[self.index];
            self.index = self.evaluate(token);
            return true;
        }
        if self.include_stack.len() > 0 && self.src_pointer() < self.current_source().len() {
            {
                let src_i = self.src_pointer();
                let raw = self.current_source()[src_i].clone();
                let token = self.parse(&raw);
                self.move_src_pointer();
                self.tokens.push(token);
                self.index = self.evaluate(token);
            }
            return true;
        }
        return false;
    }

    pub fn interpret(&mut self) {
        loop {
            while self.index < self.tokens.len() {
                let token = self.tokens[self.index];
                self.index = self.evaluate(token);
            }
            if self.include_stack.len() == 0 || self.src_pointer() >= self.current_source().len() {
                break;
            }
            let src_i = self.src_pointer();
            let raw = self.current_source()[src_i].clone();
            let token = self.parse(&raw);
            self.move_src_pointer();
            self.tokens.push(token);
            self.index = self.evaluate(token);
        }
    }

    pub fn parse(&mut self, raw_token: &str) -> Token {
        if let Some(Control(Mode::Comment)) = self.ctrl.last() {
            if let Some(Nat::CloseParen) = self.natives.get(raw_token) {
                self.ctrl.pop();
            }
            return Empty
        }
        if let Some(Control(Mode::Def)) = self.ctrl.last() {
            self.ctrl.pop();
            if self.syms.iter().any(|e| *e == raw_token) {
                self.panic("Symbol already defined");
            }
            self.syms.push(raw_token.to_string());
            return Symbol(self.syms.len() - 1);
        }
        if let Some(Control(Mode::Var)) = self.ctrl.last() {
            self.ctrl.pop();
            if self.syms.iter().any(|e| *e == raw_token) {
                self.print_trace();
                panic!("Symbol {} already defined", raw_token);
            }
            self.vars.push(Number(0.));
            self.syms.push(raw_token.to_string());
            self.tokens.push(Empty);
            self.tokens.push(Symbol(self.syms.len() - 1));
            self.tokens.push(Native(Nat::OpenBrace));
            self.tokens.push(Var(self.vars.len() - 1));
            self.tokens.push(Native(Nat::CloseBrace));
            self.tokens.push(Native(Nat::Semicolon));
            return Empty;
        }
        // native
        if let Some(native) = self.natives.get(raw_token) {
            return Native(*native)
        }
        // number
        if let Some(number) = raw_token.parse::<f64>().ok() {
            return Number(number);
        }
        // string
        if raw_token.starts_with("\"") && raw_token.ends_with("\"") {
            let s = raw_token[1..raw_token.len()-1]
                .to_string()
                .replace("\\n", "\n");
            self.strs.push(s);
            return Str(self.strs.len() - 1);
        }
        // word in dict
        if let Some(symb_i) = self.syms.iter().position(|w| w == raw_token) {
            if let Some(entry) = self.dict.iter().find(|e| e.symbol == symb_i) {
                return entry.token
            }
        }
        self.print_trace();
        panic!("unknown word '{}'", raw_token)
    }

    pub fn evaluate(&mut self, token: Token) -> usize {
        if let Some(Control(Mode::Def)) = self.ctrl.last() {
            return self.index + 1;
        }
        if let Some(Control(Mode::Quote)) = self.ctrl.last() {
            self.ctrl.pop();
            self.stack.push(token);
            return self.index + 1;
        }
        if let Some(Control(Mode::Compile)) = self.ctrl.last() {
            if token == Native(Nat::OpenBrace) {
                self.ctrl.push(Control(Mode::Compile));
            }
            else if token == Native(Nat::CloseBrace) {
                self.ctrl.pop();
            }
            return self.index + 1;
        }
        match token {
            Native(nat) => return self.evaluate_native(nat),
            Number(x) => self.stack.push(Number(x)),
            Var(x) => self.stack.push(Var(x)),
            Array(x) => self.stack.push(Array(x)),
            Control(_) => self.panic("cannot evaluate a control token"),
            Jump(index) => {
                self.ctrl.push(Jump(self.index + 1));
                return index;
            }
            Bool(x) => self.stack.push(Bool(x)),
            Empty => {},
            Symbol(index) => self.stack.push(Symbol(index)),
            Str(index) => self.stack.push(Str(index)),
        }
        return self.index + 1;
    }

    pub fn serialize_token(&self, token: &Token) -> String {
        return match token {
            Jump(jmp) => {
                if let Some(word) = self.dict.iter().find(|e| e.token == Jump(*jmp)) {
                    self.syms[word.symbol].clone()
                } else {
                    format!("Jump({})", jmp)
                }
            },
            Symbol(i) => self.syms[i.clone()].clone(),
            Str(i) => format!("\"{}\"", self.strs[i.clone()]),
            Empty => "".to_string(),
            _ => token.to_string().clone(),
        }
    }

    pub fn print_trace(&self) {
        let from = self.index - min(15, self.index);
        let to = min(from, self.tokens.len()-1);
        let context = self.tokens[from..=to].iter();
        let strings: Vec<String> = context.map(|x| self.serialize_token(x)).collect();
        println!("\x1b[93m{}\x1b[0m", strings.join(" "));
    }

    pub fn panic(&self, msg: &'static str) -> ! {
        if self.options.panic_report {
            self.print_trace();
            print!("data stack: "); self.stack.print();
            print!("ctrl stack: "); self.ctrl.print();
            print!("loop stack: "); self.loops.print();
            println!("token pointer {}", self.index);
            panic!("{}", msg);
        }
        panic!("{}. run with --debug to inspect stacks", msg);
    }
}
