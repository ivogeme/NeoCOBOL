use rust_decimal::Decimal;
use std::collections::HashMap;
use std::rc::Rc;
use std::env;
use std::str::FromStr;

mod avisos;
mod cli;
mod diagnostico;
mod json;
use diagnostico::{NeoErro, Posicao};

// ================================================================
// NeoCOBOL 0.6.1.1
//
// Foco desta versão: consistência da linguagem (0.6.1: avisos e vários erros de uma vez).
// - código de erro por tipo de erro (NEO1xxx a NEO3xxx)
// - trecho do código com indicador da posição e dica de correção
// - comando check e saída limpa por padrão (--detalhes mostra as etapas)
//
// Da 0.5.1.1 (correções; quebra compatibilidade com a 0.5.1):
// - escopo do runtime: funções só enxergam parâmetros, locais e globais
// - `not` vale sobre a comparação inteira
// - global usada antes de declarar agora é erro
// - escapes em textos: \" \\ \n \t
// - interpolação calculada ao criar o texto, com análise semântica
// - chamada de função como instrução
//
// Herdado da 0.5.1:
// - funções com parâmetros tipados e retorno tipado
// - análise semântica completa dos corpos das funções
// - limite de profundidade de chamadas
// - linha + coluna em tokens, AST e erros
// - true/false separados do tipo boolean
// - parser defensivo, sem unwrap/unreachable em entrada do usuário
// - mensagens de erro mais detalhadas
// - suíte de testes para erros e casos extremos
// ================================================================

const MAX_PROFUNDIDADE_FUNCAO: usize = 256;
const MAX_PROFUNDIDADE_PARSER: usize = 150;
const MAX_OPERADORES_POR_INSTRUCAO: usize = 1000;
const MAX_ERROS_DO_PARSER: usize = 100;

#[derive(Debug, Clone, PartialEq, Eq)]
enum Tipo {
    Decimal,
    String,
    Boolean,
    Vazio,
}

impl Tipo {
    fn nome(&self) -> &'static str {
        match self {
            Tipo::Decimal => "decimal",
            Tipo::String => "string",
            Tipo::Boolean => "boolean",
            Tipo::Vazio => "vazio",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
enum NeoValor {
    Decimal(Decimal),
    String(String),
    Boolean(bool),
    Vazio,
}

impl NeoValor {
    fn tipo(&self) -> Tipo {
        match self {
            NeoValor::Decimal(_) => Tipo::Decimal,
            NeoValor::String(_) => Tipo::String,
            NeoValor::Boolean(_) => Tipo::Boolean,
            NeoValor::Vazio => Tipo::Vazio,
        }
    }

    fn texto(&self) -> String {
        match self {
            NeoValor::Decimal(v) => v.to_string(),
            NeoValor::String(v) => v.clone(),
            NeoValor::Boolean(v) => v.to_string(),
            NeoValor::Vazio => String::new(),
        }
    }
}

// ================================================================
// TOKENS
// ================================================================

#[derive(Debug, Clone, PartialEq, Eq)]
enum TokenKind {
    DecimalTipo,
    StringTipo,
    BooleanTipo,
    VazioTipo,

    Verdadeiro,
    Falso,

    Display,
    If,
    Else,
    End,
    While,
    Func,
    Return,

    And,
    Or,
    Not,

    Identificador,
    Numero,
    Texto,

    Mais,
    Menos,
    Multiplica,
    Divide,
    Modulo,

    Igual,
    IgualIgual,
    Diferente,
    Maior,
    Menor,
    MaiorIgual,
    MenorIgual,

    MaisIgual,
    MenosIgual,
    MultiplicaIgual,
    DivideIgual,
    ModuloIgual,

    AbrePar,
    FechaPar,
    Virgula,
    DoisPontos,
    Seta,

    Fim,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Token {
    kind: TokenKind,
    texto: String,
    pos: Posicao,
}

const MAX_ERROS_LEXICOS: usize = 100;

fn lex(codigo: &str) -> Result<Vec<Token>, NeoErro> {
    let (tokens, erros) = lex_tudo(codigo);
    match erros.into_iter().next() {
        Some(erro) => Err(erro),
        None => Ok(tokens),
    }
}

// Lê o código inteiro: um caractere inválido vira um erro e a leitura continua.
fn lex_tudo(codigo: &str) -> (Vec<Token>, Vec<NeoErro>) {
    let mut tokens = Vec::new();
    let mut erros: Vec<NeoErro> = Vec::new();

    'linhas: for (indice_linha, linha) in codigo.lines().enumerate() {
        let linha_numero = indice_linha + 1;
        let chars: Vec<char> = linha.chars().collect();
        let mut i = 0usize;

        while i < chars.len() {
            if erros.len() >= MAX_ERROS_LEXICOS {
                break 'linhas;
            }
            let c = chars[i];
            let coluna = i + 1;
            let pos = Posicao::nova(linha_numero, coluna);

            if c.is_whitespace() {
                i += 1;
                continue;
            }

            if c == '#' {
                break;
            }

            if c == '"' {
                i += 1;
                let mut texto = String::new();
                let mut fechou = false;

                while i < chars.len() {
                    let ch = chars[i];
                    if ch == '\\' && i + 1 < chars.len() {
                        let traduzido = match chars[i + 1] {
                            '"' => Some('"'),
                            '\\' => Some('\\'),
                            'n' => Some('\n'),
                            't' => Some('\t'),
                            _ => None,
                        };
                        if let Some(c) = traduzido {
                            texto.push(c);
                            i += 2;
                            continue;
                        }
                    }
                    if ch == '"' {
                        fechou = true;
                        i += 1;
                        break;
                    }
                    texto.push(ch);
                    i += 1;
                }

                if !fechou {
                    erros.push(NeoErro::Lexico {
                        pos: pos.ate(chars.len() + 1),
                        codigo: "NEO1002",
                        mensagem: format!(
                            "String não terminada. A string começou na coluna {} e deveria terminar com '\"'.",
                            coluna
                        ),
                    });
                    continue;
                }

                tokens.push(Token {
                    kind: TokenKind::Texto,
                    texto,
                    pos: pos.ate(i + 1),
                });
                continue;
            }

            if c.is_ascii_digit() {
                let inicio = i;
                let mut pontos = 0usize;
                let mut ponto_repetido = false;

                while i < chars.len() {
                    let ch = chars[i];
                    if ch.is_ascii_digit() {
                        i += 1;
                    } else if ch == '.' {
                        pontos += 1;
                        if pontos == 2 {
                            ponto_repetido = true;
                            erros.push(NeoErro::Lexico {
                                pos: Posicao::nova(linha_numero, i + 1).ate(i + 2),
                                codigo: "NEO1003",
                                mensagem:
                                    "Número possui mais de um ponto decimal. Exemplo válido: 12.50."
                                        .into(),
                            });
                        }
                        i += 1;
                    } else {
                        break;
                    }
                }
                if ponto_repetido {
                    continue;
                }

                let texto: String = chars[inicio..i].iter().collect();
                if Decimal::from_str(&texto).is_err() {
                    erros.push(NeoErro::Lexico {
                        pos: pos.ate(i + 1),
                        codigo: "NEO1003",
                        mensagem: format!("Número decimal inválido: '{}'.", texto),
                    });
                    continue;
                }

                tokens.push(Token {
                    kind: TokenKind::Numero,
                    texto,
                    pos: pos.ate(i + 1),
                });
                continue;
            }

            if c.is_alphabetic() || c == '_' {
                let inicio = i;
                i += 1;
                while i < chars.len() {
                    let ch = chars[i];
                    if ch.is_alphanumeric() || ch == '_' {
                        i += 1;
                    } else {
                        break;
                    }
                }

                let palavra: String = chars[inicio..i].iter().collect();
                let kind = match palavra.as_str() {
                    "decimal" => TokenKind::DecimalTipo,
                    "string" => TokenKind::StringTipo,
                    "boolean" => TokenKind::BooleanTipo,
                    "vazio" => TokenKind::VazioTipo,
                    "true" => TokenKind::Verdadeiro,
                    "false" => TokenKind::Falso,
                    "display" => TokenKind::Display,
                    "if" => TokenKind::If,
                    "else" => TokenKind::Else,
                    "end" => TokenKind::End,
                    "while" => TokenKind::While,
                    "func" => TokenKind::Func,
                    "return" => TokenKind::Return,
                    "and" => TokenKind::And,
                    "or" => TokenKind::Or,
                    "not" => TokenKind::Not,
                    _ => TokenKind::Identificador,
                };

                tokens.push(Token {
                    kind,
                    texto: palavra,
                    pos: pos.ate(i + 1),
                });
                continue;
            }

            let mut token = None;
            let mut consumo = 1usize;

            match c {
                '+' => {
                    if i + 1 < chars.len() && chars[i + 1] == '=' {
                        token = Some((TokenKind::MaisIgual, "+="));
                        consumo = 2;
                    } else {
                        token = Some((TokenKind::Mais, "+"));
                    }
                }
                '-' => {
                    if i + 1 < chars.len() && chars[i + 1] == '=' {
                        token = Some((TokenKind::MenosIgual, "-="));
                        consumo = 2;
                    } else if i + 1 < chars.len() && chars[i + 1] == '>' {
                        token = Some((TokenKind::Seta, "->"));
                        consumo = 2;
                    } else {
                        token = Some((TokenKind::Menos, "-"));
                    }
                }
                '*' => {
                    if i + 1 < chars.len() && chars[i + 1] == '=' {
                        token = Some((TokenKind::MultiplicaIgual, "*="));
                        consumo = 2;
                    } else {
                        token = Some((TokenKind::Multiplica, "*"));
                    }
                }
                '/' => {
                    if i + 1 < chars.len() && chars[i + 1] == '=' {
                        token = Some((TokenKind::DivideIgual, "/="));
                        consumo = 2;
                    } else {
                        token = Some((TokenKind::Divide, "/"));
                    }
                }
                '%' => {
                    if i + 1 < chars.len() && chars[i + 1] == '=' {
                        token = Some((TokenKind::ModuloIgual, "%="));
                        consumo = 2;
                    } else {
                        token = Some((TokenKind::Modulo, "%"));
                    }
                }
                '=' => {
                    if i + 1 < chars.len() && chars[i + 1] == '=' {
                        token = Some((TokenKind::IgualIgual, "=="));
                        consumo = 2;
                    } else {
                        token = Some((TokenKind::Igual, "="));
                    }
                }
                '!' => {
                    if i + 1 < chars.len() && chars[i + 1] == '=' {
                        token = Some((TokenKind::Diferente, "!="));
                        consumo = 2;
                    } else {
                        erros.push(NeoErro::Lexico {
                            pos: pos.ate(coluna + 1),
                            codigo: "NEO1004",
                            mensagem: "Caractere '!' isolado. Use '!=' para diferença.".into(),
                        });
                        i += 1;
                        continue;
                    }
                }
                '>' => {
                    if i + 1 < chars.len() && chars[i + 1] == '=' {
                        token = Some((TokenKind::MaiorIgual, ">="));
                        consumo = 2;
                    } else {
                        token = Some((TokenKind::Maior, ">"));
                    }
                }
                '<' => {
                    if i + 1 < chars.len() && chars[i + 1] == '=' {
                        token = Some((TokenKind::MenorIgual, "<="));
                        consumo = 2;
                    } else {
                        token = Some((TokenKind::Menor, "<"));
                    }
                }
                '(' => token = Some((TokenKind::AbrePar, "(")),
                ')' => token = Some((TokenKind::FechaPar, ")")),
                ',' => token = Some((TokenKind::Virgula, ",")),
                ':' => token = Some((TokenKind::DoisPontos, ":")),
                _ => {}
            }

            if let Some((kind, texto)) = token {
                tokens.push(Token {
                    kind,
                    texto: texto.into(),
                    pos: pos.ate(coluna + consumo),
                });
                i += consumo;
            } else {
                erros.push(NeoErro::Lexico {
                    pos: pos.ate(coluna + 1),
                    codigo: "NEO1001",
                    mensagem: format!("Caractere desconhecido '{}'.", c),
                });
                i += 1;
            }
        }
    }

    let ultima_linha = codigo.lines().count().max(1);
    let ultima_coluna = codigo
        .lines()
        .last()
        .map(|l| l.chars().count() + 1)
        .unwrap_or(1);

    tokens.push(Token {
        kind: TokenKind::Fim,
        texto: String::new(),
        pos: Posicao::nova(ultima_linha, ultima_coluna),
    });

    (tokens, erros)
}

// ================================================================
// AST
// ================================================================

#[derive(Debug, Clone)]
struct Expr {
    kind: Expressao,
    pos: Posicao,
}

#[derive(Debug, Clone)]
enum ParteTexto {
    Literal(String),
    Valor(Expr),
}

#[derive(Debug, Clone)]
enum Expressao {
    Interpolada(Vec<ParteTexto>),
    Decimal(Decimal),
    String(String),
    Boolean(bool),
    Variavel(String),
    Soma(Box<Expr>, Box<Expr>),
    Subtracao(Box<Expr>, Box<Expr>),
    Multiplicacao(Box<Expr>, Box<Expr>),
    Divisao(Box<Expr>, Box<Expr>),
    Modulo(Box<Expr>, Box<Expr>),
    Negativo(Box<Expr>),
    Maior(Box<Expr>, Box<Expr>),
    Menor(Box<Expr>, Box<Expr>),
    MaiorIgual(Box<Expr>, Box<Expr>),
    MenorIgual(Box<Expr>, Box<Expr>),
    Igual(Box<Expr>, Box<Expr>),
    Diferente(Box<Expr>, Box<Expr>),
    And(Box<Expr>, Box<Expr>),
    Or(Box<Expr>, Box<Expr>),
    Not(Box<Expr>),
    Chamada { nome: String, argumentos: Vec<Expr> },
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum OperadorAtribuicao {
    Igual,
    Mais,
    Menos,
    Multiplica,
    Divide,
    Modulo,
}

#[derive(Debug, Clone)]
enum Instrucao {
    Declarar {
        tipo: Tipo,
        nome: String,
        valor: Expr,
        pos: Posicao,
    },
    Atribuir {
        nome: String,
        operador: OperadorAtribuicao,
        valor: Expr,
        pos: Posicao,
    },
    Display {
        valor: Expr,
        pos: Posicao,
    },
    If {
        condicao: Expr,
        verdadeiro: Vec<Instrucao>,
        falso: Vec<Instrucao>,
        pos: Posicao,
    },
    While {
        condicao: Expr,
        bloco: Vec<Instrucao>,
        pos: Posicao,
    },
    Funcao {
        nome: String,
        parametros: Vec<Parametro>,
        retorno: Tipo,
        bloco: Vec<Instrucao>,
        pos: Posicao,
    },
    Expressao {
        valor: Expr,
        pos: Posicao,
    },
    Return {
        valor: Option<Expr>,
        pos: Posicao,
    },
}

#[derive(Debug, Clone)]
struct Parametro {
    nome: String,
    tipo: Tipo,
    pos: Posicao,
}

impl Instrucao {
    fn pos(&self) -> Posicao {
        match self {
            Instrucao::Declarar { pos, .. }
            | Instrucao::Atribuir { pos, .. }
            | Instrucao::Display { pos, .. }
            | Instrucao::If { pos, .. }
            | Instrucao::While { pos, .. }
            | Instrucao::Funcao { pos, .. }
            | Instrucao::Return { pos, .. }
            | Instrucao::Expressao { pos, .. } => *pos,
        }
    }
}

// ================================================================
// PARSER
// ================================================================

struct Parser {
    tokens: Vec<Token>,
    atual: usize,
    profundidade: usize,
    operadores: usize,
    sugestao: Option<String>,
    erros: Vec<Achado>,
    parado: bool,
}

impl Parser {
    fn novo(tokens: Vec<Token>) -> Self {
        Self {
            tokens,
            atual: 0,
            profundidade: 0,
            operadores: 0,
            sugestao: None,
            erros: Vec::new(),
            parado: false,
        }
    }

    fn atual(&self) -> Option<&Token> {
        self.tokens.get(self.atual)
    }

    fn token_atual_seguro(&self) -> Token {
        self.atual().cloned().unwrap_or(Token {
            kind: TokenKind::Fim,
            texto: String::new(),
            pos: Posicao::nova(1, 1),
        })
    }

    fn avancar(&mut self) {
        if self.atual + 1 < self.tokens.len() {
            self.atual += 1;
        } else if self.tokens.is_empty() {
            self.atual = 0;
        }
    }

    fn consumir(&mut self, esperado: TokenKind) -> Result<Token, NeoErro> {
        let token = self.token_atual_seguro();
        if token.kind == esperado {
            self.avancar();
            Ok(token)
        } else {
            Err(NeoErro::Sintaxe {
                pos: token.pos,
                codigo: "NEO1103",
                mensagem: format!(
                    "Esperado {}, mas encontrado '{}'.",
                    nome_token(&esperado),
                    token.texto
                ),
            })
        }
    }

    // Guarda o erro e, se ele for fatal (aninhamento excessivo) ou se o limite
    // de erros foi atingido, para a leitura.
    fn registrar_erro(&mut self, erro: NeoErro) {
        if self.parado {
            return;
        }
        let sugestao = self.sugestao.take();
        let fatal = matches!(&erro, NeoErro::Sintaxe { codigo, .. } if *codigo == "NEO1107");
        self.erros.push((erro, sugestao));
        if fatal || self.erros.len() >= MAX_ERROS_DO_PARSER {
            self.parado = true;
            self.atual = self.tokens.len().saturating_sub(1);
        }
    }

    // Depois de um erro: garante que a leitura avança e pula o resto da linha.
    fn recuperar(&mut self, inicio: usize, linha_do_erro: usize) {
        if self.atual <= inicio && self.token_atual_seguro().kind != TokenKind::Fim {
            self.avancar();
        }
        loop {
            let token = self.token_atual_seguro();
            if token.kind == TokenKind::Fim || token.pos.linha > linha_do_erro {
                break;
            }
            let antes = self.atual;
            self.avancar();
            if self.atual == antes {
                break;
            }
        }
    }

    fn analisar_tudo(&mut self) -> Vec<Instrucao> {
        let mut resultado = Vec::new();
        loop {
            let token = self.token_atual_seguro();
            if token.kind == TokenKind::Fim {
                break;
            }
            // Um 'end' ou 'else' solto depois de um erro costuma ser consequência dele.
            if !self.erros.is_empty() && matches!(token.kind, TokenKind::End | TokenKind::Else) {
                let antes = self.atual;
                self.avancar();
                if self.atual == antes {
                    break;
                }
                continue;
            }
            let inicio = self.atual;
            match self.instrucao() {
                Ok(instrucao) => resultado.push(instrucao),
                Err(erro) => {
                    let linha = erro.para_diagnostico().pos.linha;
                    self.registrar_erro(erro);
                    self.recuperar(inicio, linha);
                }
            }
            if self.atual <= inicio {
                if self.token_atual_seguro().kind == TokenKind::Fim {
                    break;
                }
                self.avancar();
            }
        }
        resultado
    }

    // Usado só pelos testes: devolve o primeiro erro, se houver.
    #[cfg(test)]
    fn analisar(&mut self) -> Result<Vec<Instrucao>, NeoErro> {
        if self.tokens.is_empty() {
            return Err(NeoErro::Sintaxe {
                pos: Posicao::nova(1, 1),
                codigo: "NEO1108",
                mensagem: "Fluxo de tokens vazio. Era esperado pelo menos o marcador de fim."
                    .into(),
            });
        }
        let programa = self.analisar_tudo();
        match self.erros.first() {
            Some((erro, _)) => Err(erro.clone()),
            None => Ok(programa),
        }
    }

    fn instrucao(&mut self) -> Result<Instrucao, NeoErro> {
        self.entrar_nivel()?;
        self.operadores = 0;
        let resultado = self.instrucao_interno();
        self.sair_nivel();
        resultado
    }

    fn instrucao_interno(&mut self) -> Result<Instrucao, NeoErro> {
        let token = self.token_atual_seguro();
        match token.kind {
            TokenKind::DecimalTipo | TokenKind::StringTipo | TokenKind::BooleanTipo => {
                self.declaracao()
            }
            TokenKind::Display => self.display(),
            TokenKind::If => self.if_instrucao(),
            TokenKind::While => self.while_instrucao(),
            TokenKind::Func => self.funcao(),
            TokenKind::Return => self.retorno(),
            TokenKind::Identificador => {
                let proximo = self.tokens.get(self.atual + 1).map(|t| t.kind.clone());
                if proximo == Some(TokenKind::AbrePar) {
                    let valor = self.primario()?;
                    Ok(Instrucao::Expressao {
                        valor,
                        pos: token.pos,
                    })
                } else {
                    self.atribuicao()
                }
            }
            _ => Err(NeoErro::Sintaxe {
                pos: token.pos,
                codigo: "NEO1101",
                mensagem: format!(
                    "Instrução inesperada '{}'. Esperado início de declaração, atribuição, display, if, while, func ou return.",
                    token.texto
                ),
            }),
        }
    }

    fn declaracao(&mut self) -> Result<Instrucao, NeoErro> {
        let token = self.token_atual_seguro();
        let tipo = match token.kind {
            TokenKind::DecimalTipo => Tipo::Decimal,
            TokenKind::StringTipo => Tipo::String,
            TokenKind::BooleanTipo => Tipo::Boolean,
            _ => {
                return Err(NeoErro::Sintaxe {
                    pos: token.pos,
                    codigo: "NEO1104",
                    mensagem: "Tipo inválido em declaração.".into(),
                });
            }
        };
        self.avancar();

        let nome = self.consumir(TokenKind::Identificador)?;
        self.consumir(TokenKind::Igual)?;
        let valor = self.expressao()?;

        Ok(Instrucao::Declarar {
            tipo,
            nome: nome.texto,
            valor,
            pos: nome.pos,
        })
    }

    fn atribuicao(&mut self) -> Result<Instrucao, NeoErro> {
        let nome = self.consumir(TokenKind::Identificador)?;
        let pos = nome.pos;
        let operador = match self.token_atual_seguro().kind {
            TokenKind::Igual => OperadorAtribuicao::Igual,
            TokenKind::MaisIgual => OperadorAtribuicao::Mais,
            TokenKind::MenosIgual => OperadorAtribuicao::Menos,
            TokenKind::MultiplicaIgual => OperadorAtribuicao::Multiplica,
            TokenKind::DivideIgual => OperadorAtribuicao::Divide,
            TokenKind::ModuloIgual => OperadorAtribuicao::Modulo,
            _ => {
                self.sugestao = sugerir_palavra(&nome.texto);
                let t = self.token_atual_seguro();
                let pos_do_erro = if self.sugestao.is_some() { nome.pos } else { t.pos };
                return Err(NeoErro::Sintaxe {
                    pos: pos_do_erro,
                    codigo: "NEO1105",
                    mensagem: "Esperado '=', '+=', '-=', '*=', '/=' ou '%=' após o identificador."
                        .into(),
                });
            }
        };
        self.avancar();
        let valor = self.expressao()?;
        Ok(Instrucao::Atribuir {
            nome: nome.texto,
            operador,
            valor,
            pos,
        })
    }

    fn display(&mut self) -> Result<Instrucao, NeoErro> {
        let token = self.consumir(TokenKind::Display)?;
        let valor = self.expressao()?;
        Ok(Instrucao::Display {
            valor,
            pos: token.pos,
        })
    }

    fn if_instrucao(&mut self) -> Result<Instrucao, NeoErro> {
        let token = self.consumir(TokenKind::If)?;
        let condicao = self.expressao()?;
        let verdadeiro = self.bloco_ate(&[TokenKind::Else, TokenKind::End, TokenKind::Fim])?;
        let falso = if self.token_atual_seguro().kind == TokenKind::Else {
            self.avancar();
            self.bloco_ate(&[TokenKind::End, TokenKind::Fim])?
        } else {
            Vec::new()
        };
        self.consumir(TokenKind::End)?;
        Ok(Instrucao::If {
            condicao,
            verdadeiro,
            falso,
            pos: token.pos,
        })
    }

    fn while_instrucao(&mut self) -> Result<Instrucao, NeoErro> {
        let token = self.consumir(TokenKind::While)?;
        let condicao = self.expressao()?;
        let bloco = self.bloco_ate(&[TokenKind::End, TokenKind::Fim])?;
        self.consumir(TokenKind::End)?;
        Ok(Instrucao::While {
            condicao,
            bloco,
            pos: token.pos,
        })
    }

    fn bloco_ate(&mut self, finais: &[TokenKind]) -> Result<Vec<Instrucao>, NeoErro> {
        let mut bloco = Vec::new();
        loop {
            let token = self.token_atual_seguro();
            if token.kind == TokenKind::Fim || finais.iter().any(|k| *k == token.kind) {
                break;
            }
            let inicio = self.atual;
            match self.instrucao() {
                Ok(instrucao) => bloco.push(instrucao),
                Err(erro) => {
                    let linha = erro.para_diagnostico().pos.linha;
                    self.registrar_erro(erro);
                    self.recuperar(inicio, linha);
                }
            }
            if self.atual <= inicio {
                if self.token_atual_seguro().kind == TokenKind::Fim {
                    break;
                }
                self.avancar();
            }
        }
        Ok(bloco)
    }

    fn funcao(&mut self) -> Result<Instrucao, NeoErro> {
        self.consumir(TokenKind::Func)?;
        let nome = self.consumir(TokenKind::Identificador)?;
        self.consumir(TokenKind::AbrePar)?;

        let mut parametros = Vec::new();
        if self.token_atual_seguro().kind != TokenKind::FechaPar {
            loop {
                let parametro = self.consumir(TokenKind::Identificador)?;
                self.consumir(TokenKind::DoisPontos)?;
                let tipo = self.tipo_funcao()?;
                parametros.push(Parametro {
                    nome: parametro.texto,
                    tipo,
                    pos: parametro.pos,
                });

                if self.token_atual_seguro().kind == TokenKind::Virgula {
                    self.avancar();
                } else {
                    break;
                }
            }
        }

        self.consumir(TokenKind::FechaPar)?;
        self.consumir(TokenKind::Seta)?;
        let retorno = self.tipo_funcao()?;
        let bloco = self.bloco_ate(&[TokenKind::End, TokenKind::Fim])?;
        self.consumir(TokenKind::End)?;

        Ok(Instrucao::Funcao {
            nome: nome.texto,
            parametros,
            retorno,
            bloco,
            pos: nome.pos,
        })
    }

    fn tipo_funcao(&mut self) -> Result<Tipo, NeoErro> {
        let token = self.token_atual_seguro();
        let tipo = match token.kind {
            TokenKind::DecimalTipo => Tipo::Decimal,
            TokenKind::StringTipo => Tipo::String,
            TokenKind::BooleanTipo => Tipo::Boolean,
            TokenKind::VazioTipo => Tipo::Vazio,
            _ => {
                return Err(NeoErro::Sintaxe {
                    pos: token.pos,
                    codigo: "NEO1104",
                    mensagem: "Esperado um tipo de função: decimal, string, boolean ou vazio."
                        .into(),
                });
            }
        };
        self.avancar();
        Ok(tipo)
    }

    fn retorno(&mut self) -> Result<Instrucao, NeoErro> {
        let token = self.consumir(TokenKind::Return)?;
        let proximo = self.token_atual_seguro();
        let sem_valor = matches!(
            proximo.kind,
            TokenKind::End | TokenKind::Else | TokenKind::Fim
        ) || proximo.pos.linha > token.pos.linha;
        let valor = if sem_valor {
            None
        } else {
            Some(self.expressao()?)
        };
        Ok(Instrucao::Return {
            valor,
            pos: token.pos,
        })
    }

    fn expressao(&mut self) -> Result<Expr, NeoErro> {
        self.or()
    }

    fn or(&mut self) -> Result<Expr, NeoErro> {
        let mut esquerda = self.and()?;
        while self.token_atual_seguro().kind == TokenKind::Or {
            let pos = self.token_atual_seguro().pos;
            self.avancar();
            self.contar_operador()?;
            let direita = self.and()?;
            esquerda = Expr {
                kind: Expressao::Or(Box::new(esquerda), Box::new(direita)),
                pos,
            };
        }
        Ok(esquerda)
    }

    fn contar_operador(&mut self) -> Result<(), NeoErro> {
        self.operadores += 1;
        if self.operadores > MAX_OPERADORES_POR_INSTRUCAO {
            return Err(NeoErro::Sintaxe {
                pos: self.token_atual_seguro().pos,
                codigo: "NEO1107",
                mensagem: "A instrução tem operadores demais. Divida o cálculo em partes menores."
                    .into(),
            });
        }
        Ok(())
    }

    fn entrar_nivel(&mut self) -> Result<(), NeoErro> {
        self.profundidade += 1;
        if self.profundidade > MAX_PROFUNDIDADE_PARSER {
            return Err(NeoErro::Sintaxe {
                pos: self.token_atual_seguro().pos,
                codigo: "NEO1107", mensagem: "O código está aninhado demais. Simplifique a expressão ou divida o bloco em partes menores.".into(),
            });
        }
        Ok(())
    }

    fn sair_nivel(&mut self) {
        self.profundidade = self.profundidade.saturating_sub(1);
    }

    fn nao(&mut self) -> Result<Expr, NeoErro> {
        self.entrar_nivel()?;
        let resultado = self.nao_interno();
        self.sair_nivel();
        resultado
    }

    fn nao_interno(&mut self) -> Result<Expr, NeoErro> {
        let token = self.token_atual_seguro();
        if token.kind == TokenKind::Not {
            self.avancar();
            let valor = self.nao()?;
            return Ok(Expr {
                kind: Expressao::Not(Box::new(valor)),
                pos: token.pos,
            });
        }
        self.comparacao()
    }

    fn and(&mut self) -> Result<Expr, NeoErro> {
        let mut esquerda = self.nao()?;
        while self.token_atual_seguro().kind == TokenKind::And {
            let pos = self.token_atual_seguro().pos;
            self.avancar();
            self.contar_operador()?;
            let direita = self.nao()?;
            esquerda = Expr {
                kind: Expressao::And(Box::new(esquerda), Box::new(direita)),
                pos,
            };
        }
        Ok(esquerda)
    }

    fn comparacao(&mut self) -> Result<Expr, NeoErro> {
        let mut esquerda = self.termo()?;
        loop {
            let kind = self.token_atual_seguro().kind.clone();
            let op = match kind {
                TokenKind::Maior => 0,
                TokenKind::Menor => 1,
                TokenKind::MaiorIgual => 2,
                TokenKind::MenorIgual => 3,
                TokenKind::IgualIgual => 4,
                TokenKind::Diferente => 5,
                _ => break,
            };
            let pos = self.token_atual_seguro().pos;
            self.avancar();
            self.contar_operador()?;
            let direita = self.termo()?;
            esquerda = Expr {
                kind: match op {
                    0 => Expressao::Maior(Box::new(esquerda), Box::new(direita)),
                    1 => Expressao::Menor(Box::new(esquerda), Box::new(direita)),
                    2 => Expressao::MaiorIgual(Box::new(esquerda), Box::new(direita)),
                    3 => Expressao::MenorIgual(Box::new(esquerda), Box::new(direita)),
                    4 => Expressao::Igual(Box::new(esquerda), Box::new(direita)),
                    _ => Expressao::Diferente(Box::new(esquerda), Box::new(direita)),
                },
                pos,
            };
        }
        Ok(esquerda)
    }

    fn termo(&mut self) -> Result<Expr, NeoErro> {
        let mut esquerda = self.fator()?;
        loop {
            let kind = self.token_atual_seguro().kind.clone();
            if kind != TokenKind::Mais && kind != TokenKind::Menos {
                break;
            }
            let pos = self.token_atual_seguro().pos;
            self.avancar();
            self.contar_operador()?;
            let direita = self.fator()?;
            esquerda = Expr {
                kind: if kind == TokenKind::Mais {
                    Expressao::Soma(Box::new(esquerda), Box::new(direita))
                } else {
                    Expressao::Subtracao(Box::new(esquerda), Box::new(direita))
                },
                pos,
            };
        }
        Ok(esquerda)
    }

    fn fator(&mut self) -> Result<Expr, NeoErro> {
        let mut esquerda = self.unario()?;
        loop {
            let kind = self.token_atual_seguro().kind.clone();
            if !matches!(
                kind,
                TokenKind::Multiplica | TokenKind::Divide | TokenKind::Modulo
            ) {
                break;
            }
            let pos = self.token_atual_seguro().pos;
            self.avancar();
            self.contar_operador()?;
            let direita = self.unario()?;
            esquerda = Expr {
                kind: match kind {
                    TokenKind::Multiplica => {
                        Expressao::Multiplicacao(Box::new(esquerda), Box::new(direita))
                    }
                    TokenKind::Divide => Expressao::Divisao(Box::new(esquerda), Box::new(direita)),
                    _ => Expressao::Modulo(Box::new(esquerda), Box::new(direita)),
                },
                pos,
            };
        }
        Ok(esquerda)
    }

    fn unario(&mut self) -> Result<Expr, NeoErro> {
        self.entrar_nivel()?;
        let resultado = self.unario_interno();
        self.sair_nivel();
        resultado
    }

    fn unario_interno(&mut self) -> Result<Expr, NeoErro> {
        let token = self.token_atual_seguro();
        if token.kind == TokenKind::Not {
            self.avancar();
            let valor = self.unario()?;
            return Ok(Expr {
                kind: Expressao::Not(Box::new(valor)),
                pos: token.pos,
            });
        }
        if token.kind == TokenKind::Menos {
            self.avancar();
            let valor = self.unario()?;
            return Ok(Expr {
                kind: Expressao::Negativo(Box::new(valor)),
                pos: token.pos,
            });
        }
        self.primario()
    }

    fn primario(&mut self) -> Result<Expr, NeoErro> {
        self.entrar_nivel()?;
        let resultado = self.primario_interno();
        self.sair_nivel();
        resultado
    }

    fn primario_interno(&mut self) -> Result<Expr, NeoErro> {
        let token = self.token_atual_seguro();
        match token.kind {
            TokenKind::Numero => {
                self.avancar();
                let valor = Decimal::from_str(&token.texto).map_err(|_| NeoErro::Sintaxe {
                    pos: token.pos,
                    codigo: "NEO1003",
                    mensagem: format!("Número decimal inválido: '{}'.", token.texto),
                })?;
                Ok(Expr {
                    kind: Expressao::Decimal(valor),
                    pos: token.pos,
                })
            }
            TokenKind::Texto => {
                self.avancar();
                Ok(Expr {
                    kind: dividir_interpolacao(&token.texto, token.pos)?,
                    pos: token.pos,
                })
            }
            TokenKind::Verdadeiro | TokenKind::Falso => {
                self.avancar();
                Ok(Expr {
                    kind: Expressao::Boolean(token.kind == TokenKind::Verdadeiro),
                    pos: token.pos,
                })
            }
            TokenKind::Identificador => {
                self.avancar();
                if self.token_atual_seguro().kind == TokenKind::AbrePar {
                    self.avancar();
                    let mut argumentos = Vec::new();
                    if self.token_atual_seguro().kind != TokenKind::FechaPar {
                        loop {
                            argumentos.push(self.expressao()?);
                            if self.token_atual_seguro().kind == TokenKind::Virgula {
                                self.avancar();
                            } else {
                                break;
                            }
                        }
                    }
                    self.consumir(TokenKind::FechaPar)?;
                    return Ok(Expr {
                        kind: Expressao::Chamada {
                            nome: token.texto,
                            argumentos,
                        },
                        pos: token.pos,
                    });
                }
                Ok(Expr {
                    kind: Expressao::Variavel(token.texto),
                    pos: token.pos,
                })
            }
            TokenKind::AbrePar => {
                self.avancar();
                let resultado = self.expressao()?;
                self.consumir(TokenKind::FechaPar)?;
                Ok(resultado)
            }
            _ => Err(NeoErro::Sintaxe {
                pos: token.pos,
                codigo: "NEO1102",
                mensagem: format!(
                    "Expressão inesperada '{}'. Esperado número, string, true, false, variável, chamada de função ou expressão entre parênteses.",
                    token.texto
                ),
            }),
        }
    }
}

fn erro_interpolacao(trecho: &str, pos: Posicao, erro: &NeoErro) -> NeoErro {
    let detalhe = match erro {
        NeoErro::Lexico { mensagem, .. }
        | NeoErro::Sintaxe { mensagem, .. }
        | NeoErro::Semantico { mensagem, .. }
        | NeoErro::Runtime { mensagem, .. } => mensagem.clone(),
        NeoErro::Tipo { contexto, .. } => contexto.clone(),
    };
    NeoErro::Sintaxe {
        pos,
        codigo: "NEO1106",
        mensagem: format!("Interpolação inválida em '{{{}}}': {}", trecho, detalhe),
    }
}

fn dividir_interpolacao(texto: &str, pos: Posicao) -> Result<Expressao, NeoErro> {
    let c: Vec<char> = texto.chars().collect();
    let mut partes: Vec<ParteTexto> = Vec::new();
    let mut literal = String::new();
    let mut i = 0usize;
    let mut tem_valor = false;

    while i < c.len() {
        if c[i] != '{' {
            literal.push(c[i]);
            i += 1;
            continue;
        }

        let inicio = i + 1;
        let mut j = inicio;
        let mut profundidade = 0usize;
        let mut achou = false;
        while j < c.len() {
            if c[j] == '(' {
                profundidade += 1;
            } else if c[j] == ')' {
                profundidade = profundidade.saturating_sub(1);
            } else if c[j] == '}' && profundidade == 0 {
                achou = true;
                break;
            }
            j += 1;
        }

        if !achou {
            literal.push('{');
            i += 1;
            continue;
        }

        let trecho: String = c[inicio..j].iter().collect();
        let corte = trecho.trim();
        if corte.is_empty() {
            literal.push_str("{}");
            i = j + 1;
            continue;
        }

        let esquerda = trecho.chars().take_while(|ch| ch.is_whitespace()).count();
        let deslocamento = inicio + esquerda;
        let mut tokens = lex(corte).map_err(|e| erro_interpolacao(corte, pos, &e))?;
        for token in tokens.iter_mut() {
            let largura = token.pos.largura();
            let nova_coluna = pos.coluna + deslocamento + token.pos.coluna;
            token.pos = Posicao::nova(pos.linha, nova_coluna).ate(nova_coluna + largura);
        }
        let mut parser = Parser::novo(tokens);
        let valor = parser.expressao()?;
        if parser.token_atual_seguro().kind != TokenKind::Fim {
            return Err(NeoErro::Sintaxe {
                pos,
                codigo: "NEO1106",
                mensagem: format!("Expressão inválida dentro da interpolação: '{}'.", corte),
            });
        }

        if !literal.is_empty() {
            partes.push(ParteTexto::Literal(std::mem::take(&mut literal)));
        }
        partes.push(ParteTexto::Valor(valor));
        tem_valor = true;
        i = j + 1;
    }

    if !tem_valor {
        return Ok(Expressao::String(literal));
    }
    if !literal.is_empty() {
        partes.push(ParteTexto::Literal(literal));
    }
    Ok(Expressao::Interpolada(partes))
}

fn nome_token(kind: &TokenKind) -> &'static str {
    match kind {
        TokenKind::DecimalTipo => "decimal",
        TokenKind::StringTipo => "string",
        TokenKind::BooleanTipo => "boolean",
        TokenKind::VazioTipo => "vazio",
        TokenKind::Verdadeiro => "true",
        TokenKind::Falso => "false",
        TokenKind::Display => "display",
        TokenKind::If => "if",
        TokenKind::Else => "else",
        TokenKind::End => "end",
        TokenKind::While => "while",
        TokenKind::Func => "func",
        TokenKind::Return => "return",
        TokenKind::And => "and",
        TokenKind::Or => "or",
        TokenKind::Not => "not",
        TokenKind::Identificador => "identificador",
        TokenKind::Numero => "número",
        TokenKind::Texto => "string literal",
        TokenKind::Mais => "+",
        TokenKind::Menos => "-",
        TokenKind::Multiplica => "*",
        TokenKind::Divide => "/",
        TokenKind::Modulo => "%",
        TokenKind::Igual => "=",
        TokenKind::IgualIgual => "==",
        TokenKind::Diferente => "!=",
        TokenKind::Maior => ">",
        TokenKind::Menor => "<",
        TokenKind::MaiorIgual => ">=",
        TokenKind::MenorIgual => "<=",
        TokenKind::MaisIgual => "+=",
        TokenKind::MenosIgual => "-=",
        TokenKind::MultiplicaIgual => "*=",
        TokenKind::DivideIgual => "/=",
        TokenKind::ModuloIgual => "%=",
        TokenKind::AbrePar => "(",
        TokenKind::FechaPar => ")",
        TokenKind::Virgula => ",",
        TokenKind::DoisPontos => ":",
        TokenKind::Seta => "->",
        TokenKind::Fim => "fim do arquivo",
    }
}

// ================================================================
// FUNÇÕES / SÍMBOLOS
// ================================================================

#[derive(Debug, Clone)]
struct Funcao {
    parametros: Vec<Parametro>,
    retorno: Tipo,
    bloco: Vec<Instrucao>,
}

#[derive(Debug, Clone)]
struct Simbolo {
    tipo: Tipo,
    pos: Posicao,
}

#[derive(Debug, Clone)]
struct AssinaturaFuncao {
    parametros: Vec<Tipo>,
    retorno: Tipo,
    pos: Posicao,
}

// ================================================================
// ANALISADOR SEMÂNTICO
// ================================================================

type Achado = (NeoErro, Option<String>);

const PALAVRAS_DA_LINGUAGEM: &[&str] = &[
    "decimal", "string", "boolean", "vazio", "true", "false", "display", "if", "else", "end",
    "while", "func", "return", "and", "or", "not",
];

// Primeiro trecho entre aspas simples de uma mensagem de erro (o nome citado).
fn nome_entre_aspas(mensagem: &str) -> Option<String> {
    let inicio = mensagem.find("'")? + 1;
    let resto = &mensagem[inicio..];
    let fim = resto.find("'")?;
    Some(resto[..fim].to_string())
}

// Distância de edição: inserir, apagar, trocar uma letra ou inverter duas
// letras vizinhas conta como um passo.
fn distancia(a: &str, b: &str) -> usize {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    let mut d = vec![vec![0usize; b.len() + 1]; a.len() + 1];
    for i in 0..=a.len() {
        d[i][0] = i;
    }
    for j in 0..=b.len() {
        d[0][j] = j;
    }
    for i in 1..=a.len() {
        for j in 1..=b.len() {
            let custo = if a[i - 1] == b[j - 1] { 0 } else { 1 };
            let mut v = (d[i - 1][j] + 1)
                .min(d[i][j - 1] + 1)
                .min(d[i - 1][j - 1] + custo);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                v = v.min(d[i - 2][j - 2] + 1);
            }
            d[i][j] = v;
        }
    }
    d[a.len()][b.len()]
}

// Escolhe o nome mais parecido com o que foi escrito (até 1 passo de diferença
// em nomes curtos e até 2 nos maiores). Maiúsculas e minúsculas não pesam.
fn mais_parecido(nome: &str, candidatos: &[String]) -> Option<String> {
    let minusculo = nome.to_lowercase();
    let tamanho = nome.chars().count();
    let limite = if tamanho <= 4 { 1 } else { 2 };
    let mut melhor: Option<(usize, &String)> = None;
    for candidato in candidatos {
        if candidato == nome {
            continue;
        }
        let d = distancia(&minusculo, &candidato.to_lowercase());
        if d > limite || d >= tamanho {
            continue;
        }
        let melhor_que_o_atual = match melhor {
            None => true,
            Some((dm, cm)) => d < dm || (d == dm && candidato < cm),
        };
        if melhor_que_o_atual {
            melhor = Some((d, candidato));
        }
    }
    melhor.map(|(_, c)| c.clone())
}

fn sugerir_palavra(nome: &str) -> Option<String> {
    if PALAVRAS_DA_LINGUAGEM.contains(&nome) {
        return None;
    }
    let candidatos: Vec<String> = PALAVRAS_DA_LINGUAGEM.iter().map(|p| p.to_string()).collect();
    mais_parecido(nome, &candidatos)
}

struct AnalisadorSemantico {
    globais: HashMap<String, Simbolo>,
    escopos_locais: Vec<HashMap<String, Simbolo>>,
    funcoes: HashMap<String, AssinaturaFuncao>,
    funcao_atual: Option<String>,
    retorno_atual: Option<Tipo>,
    globais_declaradas: std::collections::HashSet<String>,
    erros: Vec<Achado>,
}

impl AnalisadorSemantico {
    fn novo() -> Self {
        Self {
            globais: HashMap::new(),
            escopos_locais: Vec::new(),
            funcoes: HashMap::new(),
            funcao_atual: None,
            retorno_atual: None,
            globais_declaradas: std::collections::HashSet::new(),
            erros: Vec::new(),
        }
    }

    // Guarda o erro (com uma sugestão, quando houver) e deixa a análise seguir.
    fn registrar(&mut self, resultado: Result<(), NeoErro>) {
        if let Err(erro) = resultado {
            let sugestao = self.sugestao_para(&erro);
            self.erros.push((erro, sugestao));
        }
    }

    fn sugestao_para(&self, erro: &NeoErro) -> Option<String> {
        let (codigo, mensagem) = match erro {
            NeoErro::Semantico {
                codigo, mensagem, ..
            } => (*codigo, mensagem.as_str()),
            _ => return None,
        };
        let nome = nome_entre_aspas(mensagem)?;
        let mut candidatos: Vec<String> = Vec::new();
        if codigo == "NEO2101" {
            for escopo in &self.escopos_locais {
                candidatos.extend(escopo.keys().cloned());
            }
            let todas_as_globais = self.funcao_atual.is_some();
            for global in self.globais.keys() {
                if todas_as_globais || self.globais_declaradas.contains(global) {
                    candidatos.push(global.clone());
                }
            }
        } else if codigo == "NEO2102" {
            candidatos.extend(self.funcoes.keys().cloned());
        } else {
            return None;
        }
        mais_parecido(&nome, &candidatos)
    }

    // Os erros ficam em `self.erros`. O resultado devolve o primeiro deles.
    fn analisar(&mut self, programa: &[Instrucao]) -> Result<(), NeoErro> {
        // Passo 1: registra assinaturas de todas as funções.
        for instrucao in programa {
            if let Instrucao::Funcao {
                nome,
                parametros,
                retorno,
                pos,
                ..
            } = instrucao
            {
                if let Some(anterior) = self.funcoes.get(nome) {
                    self.erros.push((
                        NeoErro::Semantico {
                            pos: *pos,
                            codigo: "NEO2104",
                            mensagem: format!(
                                "A função '{}' já foi declarada na linha {}. Cada função precisa ter um nome único.",
                                nome, anterior.pos.linha
                            ),
                        },
                        None,
                    ));
                    continue;
                }
                self.funcoes.insert(
                    nome.clone(),
                    AssinaturaFuncao {
                        parametros: parametros.iter().map(|p| p.tipo.clone()).collect(),
                        retorno: retorno.clone(),
                        pos: *pos,
                    },
                );
            }
        }

        // Passo 2: registra os tipos das variáveis globais.
        // Isso permite que funções sejam analisadas independentemente da
        // posição textual da declaração global.
        for instrucao in programa {
            if let Instrucao::Declarar {
                tipo, nome, pos, ..
            } = instrucao
            {
                if let Some(anterior) = self.globais.get(nome) {
                    self.erros.push((
                        NeoErro::Semantico {
                            pos: *pos,
                            codigo: "NEO2104",
                            mensagem: format!(
                                "A variável global '{}' já foi declarada na linha {}.",
                                nome, anterior.pos.linha
                            ),
                        },
                        None,
                    ));
                    continue;
                }
                self.globais.insert(
                    nome.clone(),
                    Simbolo {
                        tipo: tipo.clone(),
                        pos: *pos,
                    },
                );
            }
        }

        // Passo 3: analisa cada função inteira.
        for instrucao in programa {
            if let Instrucao::Funcao {
                nome,
                parametros,
                retorno,
                bloco,
                pos,
            } = instrucao
            {
                let resultado = self.analisar_funcao(nome, parametros, retorno, bloco, *pos);
                self.registrar(resultado);
            }
        }
        self.escopos_locais.clear();
        self.funcao_atual = None;
        self.retorno_atual = None;

        // Passo 4: analisa o código global. Funções são declarações, não execução.
        for instrucao in programa {
            if !matches!(instrucao, Instrucao::Funcao { .. }) {
                let resultado = self.instrucao(instrucao);
                self.registrar(resultado);
            }
        }

        match self.erros.first() {
            Some((erro, _)) => Err(erro.clone()),
            None => Ok(()),
        }
    }

    fn analisar_funcao(
        &mut self,
        nome: &str,
        parametros: &[Parametro],
        retorno: &Tipo,
        bloco: &[Instrucao],
        pos: Posicao,
    ) -> Result<(), NeoErro> {
        self.escopos_locais.clear();
        self.escopos_locais.push(HashMap::new());
        self.funcao_atual = Some(nome.to_string());
        self.retorno_atual = Some(retorno.clone());

        for parametro in parametros {
            let escopo = match self.escopos_locais.last_mut() {
                Some(e) => e,
                None => {
                    return Err(NeoErro::Semantico {
                        pos: parametro.pos,
                        codigo: "NEO2108",
                        mensagem: "Falha interna ao criar o escopo dos parâmetros.".into(),
                    });
                }
            };
            if escopo.contains_key(&parametro.nome) {
                self.erros.push((
                    NeoErro::Semantico {
                        pos: parametro.pos,
                        codigo: "NEO2104",
                        mensagem: format!(
                            "O parâmetro '{}' foi declarado mais de uma vez na função '{}'.",
                            parametro.nome, nome
                        ),
                    },
                    None,
                ));
                continue;
            }
            escopo.insert(
                parametro.nome.clone(),
                Simbolo {
                    tipo: parametro.tipo.clone(),
                    pos: parametro.pos,
                },
            );
        }

        let antes = self.erros.len();
        self.analisar_bloco(bloco);
        let sem_novos_erros = self.erros.len() == antes;

        if sem_novos_erros && *retorno != Tipo::Vazio && !bloco_garante_retorno(bloco) {
            self.erros.push((
                NeoErro::Semantico {
                    pos,
                    codigo: "NEO2106",
                    mensagem: format!(
                        "A função '{}' declara retorno '{}' mas existe um caminho que pode terminar sem 'return'.",
                        nome,
                        retorno.nome()
                    ),
                },
                None,
            ));
        }

        self.escopos_locais.clear();
        self.funcao_atual = None;
        self.retorno_atual = None;
        Ok(())
    }

    fn analisar_bloco(&mut self, instrucoes: &[Instrucao]) {
        for instrucao in instrucoes {
            let resultado = self.instrucao(instrucao);
            self.registrar(resultado);
        }
    }

    fn instrucao(&mut self, instrucao: &Instrucao) -> Result<(), NeoErro> {
        match instrucao {
            Instrucao::Declarar {
                tipo,
                nome,
                valor,
                pos,
            } => {
                let ja_existe = self
                    .escopos_locais
                    .last()
                    .map(|escopo| escopo.contains_key(nome))
                    .unwrap_or(false);
                if ja_existe {
                    return Err(NeoErro::Semantico {
                        pos: *pos,
                        codigo: "NEO2104",
                        mensagem: format!("A variável '{}' já foi declarada neste escopo.", nome),
                    });
                }

                let resultado_valor = match self.expressao(valor) {
                    Ok(tipo_valor) if tipo_valor != *tipo => Err(NeoErro::Tipo {
                        pos: valor.pos,
                        esperado: tipo.nome().into(),
                        recebido: tipo_valor.nome().into(),
                        codigo: "NEO2002",
                        contexto: format!(
                            "A declaração de '{}' exige que o valor inicial seja {}.",
                            nome,
                            tipo.nome()
                        ),
                    }),
                    Ok(_) => Ok(()),
                    Err(erro) => Err(erro),
                };

                if let Some(escopo) = self.escopos_locais.last_mut() {
                    escopo.insert(
                        nome.clone(),
                        Simbolo {
                            tipo: tipo.clone(),
                            pos: *pos,
                        },
                    );
                }
                // No nível global, o símbolo já foi registrado no primeiro passe.
                if self.funcao_atual.is_none() && self.escopos_locais.is_empty() {
                    self.globais_declaradas.insert(nome.clone());
                }
                resultado_valor?;
            }
            Instrucao::Atribuir {
                nome,
                operador,
                valor,
                pos,
            } => {
                let tipo_variavel =
                    self.buscar_variavel(nome)
                        .ok_or_else(|| NeoErro::Semantico {
                            pos: *pos,
                            codigo: "NEO2101",
                            mensagem: format!(
                                "A variável '{}' não foi declarada. Declare-a antes de usá-la.",
                                nome
                            ),
                        })?;
                let tipo_valor = self.expressao(valor)?;

                match operador {
                    OperadorAtribuicao::Igual => {
                        if tipo_variavel != tipo_valor {
                            return Err(NeoErro::Tipo {
                                pos: valor.pos,
                                esperado: tipo_variavel.nome().into(),
                                recebido: tipo_valor.nome().into(),
                                codigo: "NEO2002",
                                contexto: format!(
                                    "A variável '{}' foi declarada como {} e não pode receber {}.",
                                    nome,
                                    tipo_variavel.nome(),
                                    tipo_valor.nome()
                                ),
                            });
                        }
                    }
                    OperadorAtribuicao::Mais => {
                        let valido = (tipo_variavel == Tipo::Decimal
                            && tipo_valor == Tipo::Decimal)
                            || (tipo_variavel == Tipo::String && tipo_valor == Tipo::String);
                        if !valido {
                            return Err(NeoErro::Tipo {
                                pos: *pos,
                                esperado: "decimal + decimal ou string + string".into(),
                                recebido: format!(
                                    "{} + {}",
                                    tipo_variavel.nome(),
                                    tipo_valor.nome()
                                ),
                                codigo: "NEO2001",
                                contexto:
                                    "O operador '+=' exige dois operandos do mesmo tipo compatível."
                                        .into(),
                            });
                        }
                    }
                    OperadorAtribuicao::Menos
                    | OperadorAtribuicao::Multiplica
                    | OperadorAtribuicao::Divide
                    | OperadorAtribuicao::Modulo => {
                        if tipo_variavel != Tipo::Decimal || tipo_valor != Tipo::Decimal {
                            return Err(NeoErro::Tipo {
                                pos: *pos,
                                esperado: "decimal".into(),
                                recebido: format!(
                                    "{} e {}",
                                    tipo_variavel.nome(),
                                    tipo_valor.nome()
                                ),
                                codigo: "NEO2001",
                                contexto:
                                    "Esta atribuição composta trabalha apenas com valores decimal."
                                        .into(),
                            });
                        }
                    }
                }
            }
            Instrucao::Expressao { valor, .. } => {
                self.expressao_livre(valor)?;
            }
            Instrucao::Display { valor, .. } => {
                self.expressao(valor)?;
            }
            Instrucao::If {
                condicao,
                verdadeiro,
                falso,
                ..
            } => {
                let resultado = match self.expressao(condicao) {
                    Ok(tipo) if tipo != Tipo::Boolean => Err(NeoErro::Tipo {
                        pos: condicao.pos,
                        esperado: "boolean".into(),
                        recebido: tipo.nome().into(),
                        codigo: "NEO2003",
                        contexto: "A condição de 'if' precisa produzir true ou false.".into(),
                    }),
                    Ok(_) => Ok(()),
                    Err(erro) => Err(erro),
                };
                self.registrar(resultado);
                self.entrar_escopo();
                self.analisar_bloco(verdadeiro);
                self.sair_escopo();
                self.entrar_escopo();
                self.analisar_bloco(falso);
                self.sair_escopo();
            }
            Instrucao::While {
                condicao, bloco, ..
            } => {
                let resultado = match self.expressao(condicao) {
                    Ok(tipo) if tipo != Tipo::Boolean => Err(NeoErro::Tipo {
                        pos: condicao.pos,
                        esperado: "boolean".into(),
                        recebido: tipo.nome().into(),
                        codigo: "NEO2003",
                        contexto: "A condição de 'while' precisa produzir true ou false.".into(),
                    }),
                    Ok(_) => Ok(()),
                    Err(erro) => Err(erro),
                };
                self.registrar(resultado);
                self.entrar_escopo();
                self.analisar_bloco(bloco);
                self.sair_escopo();
            }
            Instrucao::Funcao { .. } => {
                return Err(NeoErro::Semantico {
                    pos: instrucao.pos(),
                    codigo: "NEO2107", mensagem: "Uma definição de função não pode aparecer dentro de outra função ou bloco nesta versão.".into(),
                });
            }
            Instrucao::Return { valor, pos } => {
                let retorno = match &self.retorno_atual {
                    Some(t) => t.clone(),
                    None => {
                        return Err(NeoErro::Semantico {
                            pos: *pos,
                            codigo: "NEO2105",
                            mensagem: "'return' só pode ser usado dentro de uma função.".into(),
                        });
                    }
                };

                match (retorno, valor) {
                    (Tipo::Vazio, None) => {}
                    (Tipo::Vazio, Some(expr)) => {
                        let tipo = self.expressao(expr)?;
                        return Err(NeoErro::Tipo {
                            pos: expr.pos,
                            esperado: "vazio".into(),
                            recebido: tipo.nome().into(),
                            codigo: "NEO2005", contexto: "Uma função '-> vazio' deve usar apenas 'return' sem valor, ou simplesmente terminar.".into(),
                        });
                    }
                    (esperado, None) => {
                        return Err(NeoErro::Tipo {
                            pos: *pos,
                            esperado: esperado.nome().into(),
                            recebido: "vazio".into(),
                            codigo: "NEO2005",
                            contexto: format!(
                                "A função atual exige um valor de retorno {}.",
                                esperado.nome()
                            ),
                        });
                    }
                    (esperado, Some(expr)) => {
                        let recebido = self.expressao(expr)?;
                        if esperado != recebido {
                            return Err(NeoErro::Tipo {
                                pos: expr.pos,
                                esperado: esperado.nome().into(),
                                recebido: recebido.nome().into(),
                                codigo: "NEO2005", contexto: "O valor retornado precisa ter exatamente o tipo declarado na assinatura da função.".into(),
                            });
                        }
                    }
                }
            }
        }
        Ok(())
    }

    // Toda expressão que precisa de um valor passa por aqui: chamada de
    // função `vazio` nunca é valor (NEO2006).
    fn expressao(&self, expr: &Expr) -> Result<Tipo, NeoErro> {
        let tipo = self.expressao_livre(expr)?;
        if tipo == Tipo::Vazio {
            return Err(NeoErro::Tipo {
                pos: expr.pos,
                esperado: "decimal, string ou boolean".into(),
                recebido: "vazio".into(),
                codigo: "NEO2006",
                contexto: "Uma função 'vazio' não devolve valor. Use-a sozinha, como instrução."
                    .into(),
            });
        }
        Ok(tipo)
    }

    // Igual à anterior, mas aceita `vazio`. Só a chamada solta usa esta.
    fn expressao_livre(&self, expr: &Expr) -> Result<Tipo, NeoErro> {
        match &expr.kind {
            Expressao::Interpolada(partes) => {
                for parte in partes {
                    if let ParteTexto::Valor(e) = parte {
                        self.expressao(e)?;
                    }
                }
                Ok(Tipo::String)
            }
            Expressao::Decimal(_) => Ok(Tipo::Decimal),
            Expressao::String(_) => Ok(Tipo::String),
            Expressao::Boolean(_) => Ok(Tipo::Boolean),
            Expressao::Variavel(nome) => self.buscar_variavel(nome).ok_or_else(|| NeoErro::Semantico {
                pos: expr.pos,
                codigo: "NEO2101", mensagem: format!(
                    "A variável '{}' não foi declarada. Declare-a antes de usá-la. Dentro de funções, só estão disponíveis os parâmetros, as variáveis da própria função e as globais.",
                    nome
                ),
            }),
            Expressao::Negativo(valor) => {
                let tipo = self.expressao(valor)?;
                if tipo != Tipo::Decimal {
                    return Err(NeoErro::Tipo {
                        pos: expr.pos,
                        esperado: "decimal".into(),
                        recebido: tipo.nome().into(),
                        codigo: "NEO2001", contexto: "O operador unário '-' só pode ser aplicado a decimal.".into(),
                    });
                }
                Ok(Tipo::Decimal)
            }
            Expressao::Soma(a, b) => {
                let ta = self.expressao(a)?;
                let tb = self.expressao(b)?;
                match (&ta, &tb) {
                    (Tipo::Decimal, Tipo::Decimal) | (Tipo::String, Tipo::String) => Ok(ta),
                    _ => Err(NeoErro::Tipo {
                        pos: expr.pos,
                        esperado: "decimal + decimal ou string + string".into(),
                        recebido: format!("{} + {}", ta.nome(), tb.nome()),
                        codigo: "NEO2001", contexto: "Não há conversão implícita entre os tipos.".into(),
                    }),
                }
            }
            Expressao::Subtracao(a, b)
            | Expressao::Multiplicacao(a, b)
            | Expressao::Divisao(a, b)
            | Expressao::Modulo(a, b) => {
                let ta = self.expressao(a)?;
                let tb = self.expressao(b)?;
                if ta != Tipo::Decimal || tb != Tipo::Decimal {
                    return Err(NeoErro::Tipo {
                        pos: expr.pos,
                        esperado: "decimal e decimal".into(),
                        recebido: format!("{} e {}", ta.nome(), tb.nome()),
                        codigo: "NEO2001", contexto: "Este operador aritmético trabalha somente com decimal.".into(),
                    });
                }
                Ok(Tipo::Decimal)
            }
            Expressao::Maior(a, b)
            | Expressao::Menor(a, b)
            | Expressao::MaiorIgual(a, b)
            | Expressao::MenorIgual(a, b) => {
                let ta = self.expressao(a)?;
                let tb = self.expressao(b)?;
                if ta != Tipo::Decimal || tb != Tipo::Decimal {
                    return Err(NeoErro::Tipo {
                        pos: expr.pos,
                        esperado: "decimal e decimal".into(),
                        recebido: format!("{} e {}", ta.nome(), tb.nome()),
                        codigo: "NEO2001", contexto: "Comparações ordenadas não fazem conversão automática de string ou boolean.".into(),
                    });
                }
                Ok(Tipo::Boolean)
            }
            Expressao::Igual(a, b) | Expressao::Diferente(a, b) => {
                let ta = self.expressao(a)?;
                let tb = self.expressao(b)?;
                if ta != tb {
                    return Err(NeoErro::Tipo {
                        pos: expr.pos,
                        esperado: ta.nome().into(),
                        recebido: tb.nome().into(),
                        codigo: "NEO2001", contexto: "'==' e '!=' exigem operandos do mesmo tipo.".into(),
                    });
                }
                Ok(Tipo::Boolean)
            }
            Expressao::And(a, b) | Expressao::Or(a, b) => {
                let ta = self.expressao(a)?;
                let tb = self.expressao(b)?;
                if ta != Tipo::Boolean || tb != Tipo::Boolean {
                    return Err(NeoErro::Tipo {
                        pos: expr.pos,
                        esperado: "boolean e boolean".into(),
                        recebido: format!("{} e {}", ta.nome(), tb.nome()),
                        codigo: "NEO2001", contexto: "Use 'and' e 'or' somente com condições boolean.".into(),
                    });
                }
                Ok(Tipo::Boolean)
            }
            Expressao::Not(a) => {
                let tipo = self.expressao(a)?;
                if tipo != Tipo::Boolean {
                    return Err(NeoErro::Tipo {
                        pos: expr.pos,
                        esperado: "boolean".into(),
                        recebido: tipo.nome().into(),
                        codigo: "NEO2001", contexto: "'not' só pode ser aplicado a boolean.".into(),
                    });
                }
                Ok(Tipo::Boolean)
            }
            Expressao::Chamada { nome, argumentos } => {
                let assinatura = self.funcoes.get(nome).ok_or_else(|| NeoErro::Semantico {
                    pos: expr.pos,
                    codigo: "NEO2102", mensagem: format!(
                        "A função '{}' não existe. Verifique o nome ou declare a função antes de executar o programa.",
                        nome
                    ),
                })?;
                if argumentos.len() != assinatura.parametros.len() {
                    return Err(NeoErro::Semantico {
                        pos: expr.pos,
                        codigo: "NEO2103", mensagem: format!(
                            "A função '{}' espera {} argumento(s), mas recebeu {}.",
                            nome,
                            assinatura.parametros.len(),
                            argumentos.len()
                        ),
                    });
                }
                for (indice, (argumento, esperado)) in argumentos
                    .iter()
                    .zip(assinatura.parametros.iter())
                    .enumerate()
                {
                    let recebido = self.expressao(argumento)?;
                    if recebido != *esperado {
                        return Err(NeoErro::Tipo {
                            pos: argumento.pos,
                            esperado: esperado.nome().into(),
                            recebido: recebido.nome().into(),
                            codigo: "NEO2004", contexto: format!(
                                "O argumento {} da função '{}' deveria ser {}.",
                                indice + 1,
                                nome,
                                esperado.nome()
                            ),
                        });
                    }
                }
                Ok(assinatura.retorno.clone())
            }
        }
    }

    fn buscar_variavel(&self, nome: &str) -> Option<Tipo> {
        for escopo in self.escopos_locais.iter().rev() {
            if let Some(simbolo) = escopo.get(nome) {
                return Some(simbolo.tipo.clone());
            }
        }
        if self.funcao_atual.is_none() && !self.globais_declaradas.contains(nome) {
            return None;
        }
        self.globais.get(nome).map(|s| s.tipo.clone())
    }

    fn entrar_escopo(&mut self) {
        self.escopos_locais.push(HashMap::new());
    }

    fn sair_escopo(&mut self) {
        let _ = self.escopos_locais.pop();
    }
}

fn bloco_garante_retorno(bloco: &[Instrucao]) -> bool {
    for instrucao in bloco {
        match instrucao {
            Instrucao::Return { .. } => return true,
            Instrucao::If {
                verdadeiro, falso, ..
            } => {
                if !falso.is_empty()
                    && bloco_garante_retorno(verdadeiro)
                    && bloco_garante_retorno(falso)
                {
                    return true;
                }
            }
            _ => {}
        }
    }
    false
}

// ================================================================
// RUNTIME
// ================================================================

struct Runtime {
    globais: HashMap<String, NeoValor>,
    locais: Vec<HashMap<String, NeoValor>>,
    funcoes: HashMap<String, Rc<Funcao>>,
    profundidade_funcoes: usize,
}

impl Runtime {
    fn novo() -> Self {
        Self {
            globais: HashMap::new(),
            locais: Vec::new(),
            funcoes: HashMap::new(),
            profundidade_funcoes: 0,
        }
    }

    fn executar(&mut self, programa: &[Instrucao]) -> Result<(), NeoErro> {
        for instrucao in programa {
            if let Instrucao::Funcao {
                nome,
                parametros,
                retorno,
                bloco,
                ..
            } = instrucao
            {
                self.funcoes.insert(
                    nome.clone(),
                    Rc::new(Funcao {
                        parametros: parametros.clone(),
                        retorno: retorno.clone(),
                        bloco: bloco.clone(),
                    }),
                );
            }
        }

        for instrucao in programa {
            if matches!(instrucao, Instrucao::Funcao { .. }) {
                continue;
            }
            if self.executar_instrucao(instrucao)?.is_some() {
                return Err(NeoErro::Semantico {
                    pos: instrucao.pos(),
                    codigo: "NEO2105",
                    mensagem: "'return' não pode escapar de uma função.".into(),
                });
            }
        }
        Ok(())
    }

    fn executar_instrucao(&mut self, instrucao: &Instrucao) -> Result<Option<NeoValor>, NeoErro> {
        match instrucao {
            Instrucao::Declarar {
                nome, valor, pos, ..
            } => {
                let resultado = self.avaliar(valor, *pos)?;
                if let Some(escopo) = self.locais.last_mut() {
                    escopo.insert(nome.clone(), resultado);
                } else {
                    self.globais.insert(nome.clone(), resultado);
                }
            }
            Instrucao::Atribuir {
                nome,
                operador,
                valor,
                pos,
            } => {
                let antigo = self.buscar_valor(nome).ok_or_else(|| NeoErro::Runtime {
                    pos: *pos,
                    codigo: "NEO3005",
                    mensagem: format!(
                        "A variável '{}' ainda não existe neste ponto da execução. Se ela é global, declare-a antes da primeira chamada da função que a usa.",
                        nome
                    ),
                })?;
                let novo = self.avaliar(valor, *pos)?;
                let resultado = self.aplicar_atribuicao(antigo, novo, operador, *pos)?;
                if let Some(indice) = self.encontrar_escopo_local(nome) {
                    if let Some(escopo) = self.locais.get_mut(indice) {
                        escopo.insert(nome.clone(), resultado);
                    } else {
                        return Err(NeoErro::Runtime {
                            pos: *pos,
                            codigo: "NEO3010",
                            mensagem: "Falha ao acessar o escopo local durante atribuição.".into(),
                        });
                    }
                } else if self.globais.contains_key(nome) {
                    self.globais.insert(nome.clone(), resultado);
                } else {
                    return Err(NeoErro::Runtime {
                        pos: *pos,
                        codigo: "NEO3005",
                        mensagem: format!(
                            "A variável '{}' ainda não existe neste ponto da execução. Se ela é global, declare-a antes da primeira chamada da função que a usa.",
                            nome
                        ),
                    });
                }
            }
            Instrucao::Display { valor, pos } => {
                let resultado = self.avaliar(valor, *pos)?;
                let texto = resultado.texto();
                println!("{}", texto);
            }
            Instrucao::If {
                condicao,
                verdadeiro,
                falso,
                pos,
            } => {
                let resultado = self.avaliar(condicao, *pos)?;
                match resultado {
                    NeoValor::Boolean(true) => {
                        if let Some(valor) = self.executar_bloco(verdadeiro)? {
                            return Ok(Some(valor));
                        }
                    }
                    NeoValor::Boolean(false) => {
                        if let Some(valor) = self.executar_bloco(falso)? {
                            return Ok(Some(valor));
                        }
                    }
                    outro => {
                        return Err(NeoErro::Tipo {
                            pos: *pos,
                            esperado: "boolean".into(),
                            recebido: outro.tipo().nome().into(),
                            codigo: "NEO2003",
                            contexto: "A condição de 'if' precisa ser boolean.".into(),
                        });
                    }
                }
            }
            Instrucao::While {
                condicao,
                bloco,
                pos,
            } => loop {
                let resultado = self.avaliar(condicao, *pos)?;
                match resultado {
                    NeoValor::Boolean(true) => {
                        if let Some(valor) = self.executar_bloco(bloco)? {
                            return Ok(Some(valor));
                        }
                    }
                    NeoValor::Boolean(false) => break,
                    outro => {
                        return Err(NeoErro::Tipo {
                            pos: *pos,
                            esperado: "boolean".into(),
                            recebido: outro.tipo().nome().into(),
                            codigo: "NEO2003",
                            contexto: "A condição de 'while' precisa ser boolean.".into(),
                        });
                    }
                }
            },
            Instrucao::Funcao { .. } => {}
            Instrucao::Expressao { valor, pos } => {
                self.avaliar(valor, *pos)?;
            }
            Instrucao::Return { valor, pos } => {
                if self.locais.is_empty() {
                    return Err(NeoErro::Semantico {
                        pos: *pos,
                        codigo: "NEO2105",
                        mensagem: "'return' só pode ser usado dentro de uma função.".into(),
                    });
                }
                let resultado = match valor {
                    Some(expr) => self.avaliar(expr, *pos)?,
                    None => NeoValor::Vazio,
                };
                return Ok(Some(resultado));
            }
        }
        Ok(None)
    }

    fn executar_bloco(&mut self, bloco: &[Instrucao]) -> Result<Option<NeoValor>, NeoErro> {
        self.locais.push(HashMap::new());
        for instrucao in bloco {
            match self.executar_instrucao(instrucao) {
                Ok(Some(valor)) => {
                    let _ = self.locais.pop();
                    return Ok(Some(valor));
                }
                Ok(None) => {}
                Err(erro) => {
                    let _ = self.locais.pop();
                    return Err(erro);
                }
            }
        }
        let _ = self.locais.pop();
        Ok(None)
    }

    fn avaliar(&mut self, expr: &Expr, pos_fallback: Posicao) -> Result<NeoValor, NeoErro> {
        let pos = expr.pos;
        match &expr.kind {
            Expressao::Interpolada(partes) => {
                let mut resultado = String::new();
                for parte in partes {
                    match parte {
                        ParteTexto::Literal(texto) => resultado.push_str(texto),
                        ParteTexto::Valor(e) => {
                            let valor = self.avaliar(e, pos_fallback)?;
                            resultado.push_str(&valor.texto());
                        }
                    }
                }
                Ok(NeoValor::String(resultado))
            }
            Expressao::Decimal(v) => Ok(NeoValor::Decimal(*v)),
            Expressao::String(v) => Ok(NeoValor::String(v.clone())),
            Expressao::Boolean(v) => Ok(NeoValor::Boolean(*v)),
            Expressao::Variavel(nome) => self.buscar_valor(nome).ok_or_else(|| NeoErro::Runtime {
                pos,
                codigo: "NEO3005",
                mensagem: format!(
                    "A variável '{}' ainda não existe neste ponto da execução. Se ela é global, declare-a antes da primeira chamada da função que a usa.",
                    nome
                ),
            }),
            Expressao::Negativo(valor) => match self.avaliar(valor, pos_fallback)? {
                NeoValor::Decimal(v) => Ok(NeoValor::Decimal(-v)),
                outro => Err(NeoErro::Tipo {
                    pos,
                    esperado: "decimal".into(),
                    recebido: outro.tipo().nome().into(),
                    codigo: "NEO2001",
                    contexto: "O operador '-' exige decimal.".into(),
                }),
            },
            Expressao::Soma(a, b) => {
                let va = self.avaliar(a, pos_fallback)?;
                let vb = self.avaliar(b, pos_fallback)?;
                match (va, vb) {
                    (NeoValor::Decimal(a), NeoValor::Decimal(b)) => a
                        .checked_add(b)
                        .map(NeoValor::Decimal)
                        .ok_or_else(|| NeoErro::Runtime {
                            pos,
                            codigo: "NEO3003",
                            mensagem: "Overflow aritmético em '+'.".into(),
                        }),
                    (NeoValor::String(a), NeoValor::String(b)) => {
                        Ok(NeoValor::String(format!("{}{}", a, b)))
                    }
                    (a, b) => Err(NeoErro::Tipo {
                        pos,
                        esperado: "decimal + decimal ou string + string".into(),
                        recebido: format!("{} + {}", a.tipo().nome(), b.tipo().nome()),
                        codigo: "NEO2001",
                        contexto: "Os tipos precisam ser compatíveis com '+'.".into(),
                    }),
                }
            }
            Expressao::Subtracao(a, b) => self.operacao_decimal(
                a,
                b,
                pos,
                |x, y| x.checked_sub(y),
                "decimal - decimal",
                pos_fallback,
            ),
            Expressao::Multiplicacao(a, b) => self.operacao_decimal(
                a,
                b,
                pos,
                |x, y| x.checked_mul(y),
                "decimal * decimal",
                pos_fallback,
            ),
            Expressao::Divisao(a, b) => {
                let va = self.avaliar(a, pos_fallback)?;
                let vb = self.avaliar(b, pos_fallback)?;
                match (va, vb) {
                    (NeoValor::Decimal(a), NeoValor::Decimal(b)) => {
                        if b.is_zero() {
                            Err(NeoErro::Runtime {
                                pos,
                                codigo: "NEO3001",
                                mensagem: "Divisão por zero não é permitida.".into(),
                            })
                        } else {
                            a.checked_div(b).map(NeoValor::Decimal).ok_or_else(|| {
                                NeoErro::Runtime {
                                    pos,
                                    codigo: "NEO3003",
                                    mensagem: "Overflow aritmético em '/'.".into(),
                                }
                            })
                        }
                    }
                    (a, b) => Err(NeoErro::Tipo {
                        pos,
                        esperado: "decimal / decimal".into(),
                        recebido: format!("{} / {}", a.tipo().nome(), b.tipo().nome()),
                        codigo: "NEO2001",
                        contexto: "A divisão exige dois valores decimal.".into(),
                    }),
                }
            }
            Expressao::Modulo(a, b) => {
                let va = self.avaliar(a, pos_fallback)?;
                let vb = self.avaliar(b, pos_fallback)?;
                match (va, vb) {
                    (NeoValor::Decimal(a), NeoValor::Decimal(b)) => {
                        if b.is_zero() {
                            Err(NeoErro::Runtime {
                                pos,
                                codigo: "NEO3002",
                                mensagem: "Módulo por zero não é permitido.".into(),
                            })
                        } else {
                            a.checked_rem(b).map(NeoValor::Decimal).ok_or_else(|| {
                                NeoErro::Runtime {
                                    pos,
                                    codigo: "NEO3003",
                                    mensagem: "Overflow aritmético em '%'.".into(),
                                }
                            })
                        }
                    }
                    (a, b) => Err(NeoErro::Tipo {
                        pos,
                        esperado: "decimal % decimal".into(),
                        recebido: format!("{} % {}", a.tipo().nome(), b.tipo().nome()),
                        codigo: "NEO2001",
                        contexto: "O módulo exige dois valores decimal.".into(),
                    }),
                }
            }
            Expressao::Maior(a, b) => self.comparar(a, b, pos, |x, y| x > y, pos_fallback),
            Expressao::Menor(a, b) => self.comparar(a, b, pos, |x, y| x < y, pos_fallback),
            Expressao::MaiorIgual(a, b) => self.comparar(a, b, pos, |x, y| x >= y, pos_fallback),
            Expressao::MenorIgual(a, b) => self.comparar(a, b, pos, |x, y| x <= y, pos_fallback),
            Expressao::Igual(a, b) => {
                let va = self.avaliar(a, pos_fallback)?;
                let vb = self.avaliar(b, pos_fallback)?;
                if va.tipo() != vb.tipo() {
                    return Err(NeoErro::Tipo {
                        pos,
                        esperado: va.tipo().nome().into(),
                        recebido: vb.tipo().nome().into(),
                        codigo: "NEO2001",
                        contexto: "'==' exige valores do mesmo tipo.".into(),
                    });
                }
                Ok(NeoValor::Boolean(va == vb))
            }
            Expressao::Diferente(a, b) => {
                let va = self.avaliar(a, pos_fallback)?;
                let vb = self.avaliar(b, pos_fallback)?;
                if va.tipo() != vb.tipo() {
                    return Err(NeoErro::Tipo {
                        pos,
                        esperado: va.tipo().nome().into(),
                        recebido: vb.tipo().nome().into(),
                        codigo: "NEO2001",
                        contexto: "'!=' exige valores do mesmo tipo.".into(),
                    });
                }
                Ok(NeoValor::Boolean(va != vb))
            }
            Expressao::And(a, b) => {
                let esquerda = self.obter_booleano(a, pos_fallback)?;
                if !esquerda {
                    return Ok(NeoValor::Boolean(false));
                }
                let direita = self.obter_booleano(b, pos_fallback)?;
                Ok(NeoValor::Boolean(direita))
            }
            Expressao::Or(a, b) => {
                let esquerda = self.obter_booleano(a, pos_fallback)?;
                if esquerda {
                    return Ok(NeoValor::Boolean(true));
                }
                let direita = self.obter_booleano(b, pos_fallback)?;
                Ok(NeoValor::Boolean(direita))
            }
            Expressao::Not(a) => Ok(NeoValor::Boolean(!self.obter_booleano(a, pos_fallback)?)),
            Expressao::Chamada { nome, argumentos } => self.chamar_funcao(nome, argumentos, pos),
        }
    }

    fn operacao_decimal<F>(
        &mut self,
        a: &Expr,
        b: &Expr,
        pos: Posicao,
        operacao: F,
        esperado: &str,
        pos_fallback: Posicao,
    ) -> Result<NeoValor, NeoErro>
    where
        F: Fn(Decimal, Decimal) -> Option<Decimal>,
    {
        let va = self.avaliar(a, pos_fallback)?;
        let vb = self.avaliar(b, pos_fallback)?;
        match (va, vb) {
            (NeoValor::Decimal(a), NeoValor::Decimal(b)) => match operacao(a, b) {
                Some(resultado) => Ok(NeoValor::Decimal(resultado)),
                None => Err(NeoErro::Runtime {
                    pos,
                    codigo: "NEO3003",
                    mensagem: "Overflow aritmético em operação decimal.".into(),
                }),
            },
            (a, b) => Err(NeoErro::Tipo {
                pos,
                esperado: esperado.into(),
                recebido: format!("{} e {}", a.tipo().nome(), b.tipo().nome()),
                codigo: "NEO2001",
                contexto: "A operação aritmética exige valores decimal.".into(),
            }),
        }
    }

    fn comparar<F>(
        &mut self,
        a: &Expr,
        b: &Expr,
        pos: Posicao,
        operacao: F,
        pos_fallback: Posicao,
    ) -> Result<NeoValor, NeoErro>
    where
        F: Fn(Decimal, Decimal) -> bool,
    {
        let va = self.avaliar(a, pos_fallback)?;
        let vb = self.avaliar(b, pos_fallback)?;
        match (va, vb) {
            (NeoValor::Decimal(a), NeoValor::Decimal(b)) => Ok(NeoValor::Boolean(operacao(a, b))),
            (a, b) => Err(NeoErro::Tipo {
                pos,
                esperado: "decimal e decimal".into(),
                recebido: format!("{} e {}", a.tipo().nome(), b.tipo().nome()),
                codigo: "NEO2001",
                contexto: "Comparações ordenadas exigem decimal.".into(),
            }),
        }
    }

    fn obter_booleano(&mut self, expr: &Expr, pos_fallback: Posicao) -> Result<bool, NeoErro> {
        match self.avaliar(expr, pos_fallback)? {
            NeoValor::Boolean(v) => Ok(v),
            outro => Err(NeoErro::Tipo {
                pos: expr.pos,
                esperado: "boolean".into(),
                recebido: outro.tipo().nome().into(),
                codigo: "NEO2001",
                contexto: "Era esperado true ou false.".into(),
            }),
        }
    }

    fn chamar_funcao(
        &mut self,
        nome: &str,
        argumentos: &[Expr],
        pos: Posicao,
    ) -> Result<NeoValor, NeoErro> {
        let funcao = match self.funcoes.get(nome) {
            Some(f) => Rc::clone(f),
            None => {
                return Err(NeoErro::Runtime {
                    pos,
                    codigo: "NEO3006",
                    mensagem: format!("A função '{}' não existe.", nome),
                });
            }
        };

        if argumentos.len() != funcao.parametros.len() {
            return Err(NeoErro::Runtime {
                pos,
                codigo: "NEO3007",
                mensagem: format!(
                    "A função '{}' espera {} argumento(s), mas recebeu {}.",
                    nome,
                    funcao.parametros.len(),
                    argumentos.len()
                ),
            });
        }

        if self.profundidade_funcoes >= MAX_PROFUNDIDADE_FUNCAO {
            return Err(NeoErro::Runtime {
                pos,
                codigo: "NEO3004",
                mensagem: format!(
                    "profundidade máxima de chamadas de função excedida. A função '{}' atingiu o limite de {} chamadas aninhadas. Isso normalmente indica uma recursão sem condição de parada.",
                    nome, MAX_PROFUNDIDADE_FUNCAO
                ),
            });
        }

        // Os argumentos são avaliados no ambiente do chamador.
        let mut novo_escopo = HashMap::new();
        for (indice, (parametro, argumento)) in
            funcao.parametros.iter().zip(argumentos.iter()).enumerate()
        {
            let valor = self.avaliar(argumento, pos)?;
            if valor.tipo() != parametro.tipo {
                return Err(NeoErro::Tipo {
                    pos: argumento.pos,
                    esperado: parametro.tipo.nome().into(),
                    recebido: valor.tipo().nome().into(),
                    codigo: "NEO2004",
                    contexto: format!(
                        "O argumento {} de '{}' não corresponde ao parâmetro '{}'.",
                        indice + 1,
                        nome,
                        parametro.nome
                    ),
                });
            }
            novo_escopo.insert(parametro.nome.clone(), valor);
        }

        self.profundidade_funcoes += 1;
        let locais_do_chamador = std::mem::take(&mut self.locais);
        self.locais.push(novo_escopo);

        let resultado = self.executar_corpo_funcao(&funcao.bloco);

        let _ = self.locais.pop();
        self.profundidade_funcoes = self.profundidade_funcoes.saturating_sub(1);
        self.locais = locais_do_chamador;

        let valor = resultado?;
        if valor.tipo() != funcao.retorno {
            return Err(NeoErro::Runtime {
                pos,
                codigo: "NEO3008",
                mensagem: format!(
                    "A função '{}' declarou retorno '{}' mas produziu '{}'.",
                    nome,
                    funcao.retorno.nome(),
                    valor.tipo().nome()
                ),
            });
        }
        Ok(valor)
    }

    fn executar_corpo_funcao(&mut self, bloco: &[Instrucao]) -> Result<NeoValor, NeoErro> {
        for instrucao in bloco {
            if let Some(valor) = self.executar_instrucao(instrucao)? {
                return Ok(valor);
            }
        }
        // Funções void podem terminar sem return.
        Ok(NeoValor::Vazio)
    }

    fn aplicar_atribuicao(
        &self,
        antigo: NeoValor,
        novo: NeoValor,
        operador: &OperadorAtribuicao,
        pos: Posicao,
    ) -> Result<NeoValor, NeoErro> {
        match operador {
            OperadorAtribuicao::Igual => {
                if antigo.tipo() != novo.tipo() {
                    return Err(NeoErro::Tipo {
                        pos,
                        esperado: antigo.tipo().nome().into(),
                        recebido: novo.tipo().nome().into(),
                        codigo: "NEO2002",
                        contexto: "A atribuição simples não faz conversão implícita.".into(),
                    });
                }
                Ok(novo)
            }
            OperadorAtribuicao::Mais => match (antigo, novo) {
                (NeoValor::Decimal(a), NeoValor::Decimal(b)) => a
                    .checked_add(b)
                    .map(NeoValor::Decimal)
                    .ok_or_else(|| NeoErro::Runtime {
                        pos,
                        codigo: "NEO3003",
                        mensagem: "Overflow aritmético em '+='.".into(),
                    }),
                (NeoValor::String(a), NeoValor::String(b)) => {
                    Ok(NeoValor::String(format!("{}{}", a, b)))
                }
                (a, b) => Err(NeoErro::Tipo {
                    pos,
                    esperado: "decimal + decimal ou string + string".into(),
                    recebido: format!("{} e {}", a.tipo().nome(), b.tipo().nome()),
                    codigo: "NEO2001",
                    contexto: "'+=' exige tipos compatíveis.".into(),
                }),
            },
            OperadorAtribuicao::Menos => {
                self.operacao_decimal_valores(antigo, novo, pos, |a, b| a.checked_sub(b), "-=")
            }
            OperadorAtribuicao::Multiplica => {
                self.operacao_decimal_valores(antigo, novo, pos, |a, b| a.checked_mul(b), "*=")
            }
            OperadorAtribuicao::Divide => match (antigo, novo) {
                (NeoValor::Decimal(a), NeoValor::Decimal(b)) => {
                    if b.is_zero() {
                        Err(NeoErro::Runtime {
                            pos,
                            codigo: "NEO3001",
                            mensagem: "Divisão por zero em '/=' não é permitida.".into(),
                        })
                    } else {
                        a.checked_div(b)
                            .map(NeoValor::Decimal)
                            .ok_or_else(|| NeoErro::Runtime {
                                pos,
                                codigo: "NEO3003",
                                mensagem: "Overflow aritmético em '/='.".into(),
                            })
                    }
                }
                (a, b) => Err(NeoErro::Tipo {
                    pos,
                    esperado: "decimal /= decimal".into(),
                    recebido: format!("{} e {}", a.tipo().nome(), b.tipo().nome()),
                    codigo: "NEO2001",
                    contexto: "'/=' exige decimal.".into(),
                }),
            },
            OperadorAtribuicao::Modulo => match (antigo, novo) {
                (NeoValor::Decimal(a), NeoValor::Decimal(b)) => {
                    if b.is_zero() {
                        Err(NeoErro::Runtime {
                            pos,
                            codigo: "NEO3002",
                            mensagem: "Módulo por zero em '%=' não é permitido.".into(),
                        })
                    } else {
                        a.checked_rem(b)
                            .map(NeoValor::Decimal)
                            .ok_or_else(|| NeoErro::Runtime {
                                pos,
                                codigo: "NEO3003",
                                mensagem: "Overflow aritmético em '%='.".into(),
                            })
                    }
                }
                (a, b) => Err(NeoErro::Tipo {
                    pos,
                    esperado: "decimal %= decimal".into(),
                    recebido: format!("{} e {}", a.tipo().nome(), b.tipo().nome()),
                    codigo: "NEO2001",
                    contexto: "'%=' exige decimal.".into(),
                }),
            },
        }
    }

    fn operacao_decimal_valores<F>(
        &self,
        a: NeoValor,
        b: NeoValor,
        pos: Posicao,
        operacao: F,
        nome: &str,
    ) -> Result<NeoValor, NeoErro>
    where
        F: Fn(Decimal, Decimal) -> Option<Decimal>,
    {
        match (a, b) {
            (NeoValor::Decimal(a), NeoValor::Decimal(b)) => match operacao(a, b) {
                Some(resultado) => Ok(NeoValor::Decimal(resultado)),
                None => Err(NeoErro::Runtime {
                    pos,
                    codigo: "NEO3003",
                    mensagem: format!("Overflow aritmético em '{}'.", nome),
                }),
            },
            (a, b) => Err(NeoErro::Tipo {
                pos,
                esperado: format!("decimal {} decimal", nome),
                recebido: format!("{} e {}", a.tipo().nome(), b.tipo().nome()),
                codigo: "NEO2001",
                contexto: "A operação composta exige decimal.".into(),
            }),
        }
    }

    fn buscar_valor(&self, nome: &str) -> Option<NeoValor> {
        for escopo in self.locais.iter().rev() {
            if let Some(valor) = escopo.get(nome) {
                return Some(valor.clone());
            }
        }
        self.globais.get(nome).cloned()
    }

    fn encontrar_escopo_local(&self, nome: &str) -> Option<usize> {
        for indice in (0..self.locais.len()).rev() {
            if self
                .locais
                .get(indice)
                .map(|e| e.contains_key(nome))
                .unwrap_or(false)
            {
                return Some(indice);
            }
        }
        None
    }
}

// ================================================================
// PIPELINE / MAIN
// ================================================================

struct Leitura {
    tokens: usize,
    lexico_ok: bool,
    programa: Vec<Instrucao>,
    erros: Vec<Achado>,
}

// Mantém só o primeiro erro de cada linha: os seguintes costumam ser consequência dele.
fn um_por_linha(achados: Vec<Achado>) -> Vec<Achado> {
    let mut vistas: Vec<usize> = Vec::new();
    let mut resultado = Vec::new();
    for (erro, sugestao) in achados {
        let linha = erro.para_diagnostico().pos.linha;
        if vistas.contains(&linha) {
            continue;
        }
        vistas.push(linha);
        resultado.push((erro, sugestao));
    }
    resultado
}

fn ler_programa(codigo: &str) -> Leitura {
    let (tokens, erros_lexicos) = lex_tudo(codigo);
    if !erros_lexicos.is_empty() {
        // Com erro léxico o parser leria código incompleto e inventaria erros.
        let achados: Vec<Achado> = erros_lexicos.into_iter().map(|e| (e, None)).collect();
        return Leitura {
            tokens: 0,
            lexico_ok: false,
            programa: Vec::new(),
            erros: um_por_linha(achados),
        };
    }
    let total = tokens.len();
    let mut parser = Parser::novo(tokens);
    let programa = parser.analisar_tudo();
    let erros = um_por_linha(std::mem::take(&mut parser.erros));
    Leitura {
        tokens: total,
        lexico_ok: true,
        programa: if erros.is_empty() { programa } else { Vec::new() },
        erros,
    }
}

fn verificar_programa(programa: &[Instrucao]) -> Vec<Achado> {
    let mut semantico = AnalisadorSemantico::novo();
    let _ = semantico.analisar(programa);
    semantico.erros
}

fn main() {
    let codigo = cli::principal(env::args().collect());
    if codigo != 0 {
        std::process::exit(codigo);
    }
}

// ================================================================
// TESTES
// ================================================================

#[cfg(test)]
mod testes {
    use super::*;
    use crate::diagnostico::CodigoErro;

    fn analisar(codigo: &str) -> Result<(), NeoErro> {
        let tokens = lex(codigo)?;
        let mut parser = Parser::novo(tokens);
        let programa = parser.analisar()?;
        let mut sem = AnalisadorSemantico::novo();
        sem.analisar(&programa)
    }

    fn executar(codigo: &str) -> Result<(), NeoErro> {
        let tokens = lex(codigo)?;
        let mut parser = Parser::novo(tokens);
        let programa = parser.analisar()?;
        let mut sem = AnalisadorSemantico::novo();
        sem.analisar(&programa)?;
        let mut runtime = Runtime::novo();
        runtime.executar(&programa)
    }

    #[test]
    fn booleanos_sao_tokens_separados() {
        let tokens = lex("boolean ativo = true\ndisplay false").expect("lexer deve funcionar");
        assert_eq!(tokens[0].kind, TokenKind::BooleanTipo);
        assert_eq!(tokens[3].kind, TokenKind::Verdadeiro);
        assert_eq!(tokens[4].kind, TokenKind::Display);
        assert_eq!(tokens[5].kind, TokenKind::Falso);
    }

    #[test]
    fn funcao_tipada_valida() {
        let codigo = r#"
func soma(a: decimal, b: decimal) -> decimal
    return a + b
end

decimal resultado = soma(10, 20)
display resultado
"#;
        assert!(analisar(codigo).is_ok());
    }

    #[test]
    fn parametro_com_tipo_errado_e_rejeitado() {
        let codigo = r#"
func soma(a: decimal, b: decimal) -> decimal
    return a + b
end

decimal resultado = soma(10, "20")
"#;
        let erro = analisar(codigo).expect_err("deve falhar");
        assert_eq!(erro.codigo(), CodigoErro::Tipo);
        assert!(erro.to_string().contains("argumento 2"));
        assert!(erro.to_string().contains("decimal"));
        assert!(erro.to_string().contains("string"));
    }

    #[test]
    fn corpo_da_funcao_e_analisado() {
        let codigo = r#"
func teste(x: decimal) -> decimal
    string texto = x
    return x
end
"#;
        assert!(analisar(codigo).is_err());
    }

    #[test]
    fn retorno_errado_e_rejeitado() {
        let codigo = r#"
func teste() -> decimal
    return "abc"
end
"#;
        let erro = analisar(codigo).expect_err("deve falhar");
        assert_eq!(erro.codigo(), CodigoErro::Tipo);
        assert!(erro.to_string().contains("retornado"));
    }

    #[test]
    fn retorno_em_funcao_vazio_com_valor_e_rejeitado() {
        let codigo = r#"
func teste() -> vazio
    return 10
end
"#;
        assert!(analisar(codigo).is_err());
    }

    #[test]
    fn retorno_fora_de_funcao_e_rejeitado() {
        let erro = analisar("return 10").expect_err("deve falhar");
        assert_eq!(erro.codigo(), CodigoErro::Semantico);
        assert!(
            erro.to_string()
                .contains("só pode ser usado dentro de uma função")
        );
    }

    #[test]
    fn funcao_void_sem_return_e_valida() {
        let codigo = r#"
func mostrar(nome: string) -> vazio
    display nome
end
mostrar("Neo")
"#;
        assert!(analisar(codigo).is_ok());
    }

    #[test]
    fn retorno_vazio_sem_valor_e_valido() {
        let codigo = r#"
func mostrar() -> vazio
    return
end
"#;
        assert!(analisar(codigo).is_ok());
    }

    #[test]
    fn funcao_decimal_precisa_de_retorno() {
        let codigo = r#"
func teste() -> decimal
    display "sem retorno"
end
"#;
        assert!(analisar(codigo).is_err());
    }

    #[test]
    fn funcao_nao_enxerga_local_do_chamador() {
        let codigo = r#"
func teste() -> decimal
    return x
end

if true
    decimal x = 10
    display teste()
end
"#;
        let erro = analisar(codigo).expect_err("deve falhar por escopo lexical");
        assert_eq!(erro.codigo(), CodigoErro::Semantico);
        assert!(erro.to_string().contains("x"));
    }

    #[test]
    fn funcao_pode_acessar_global() {
        let codigo = r#"
decimal x = 10
func teste() -> decimal
    return x
end

decimal y = teste()
"#;
        assert!(analisar(codigo).is_ok());
    }

    #[test]
    fn funcoes_duplicadas_sao_rejeitadas() {
        let codigo = r#"
func a() -> vazio
end
func a() -> vazio
end
"#;
        assert!(analisar(codigo).is_err());
    }

    #[test]
    fn parametros_duplicados_sao_rejeitados() {
        let codigo = r#"
func a(x: decimal, x: string) -> vazio
end
"#;
        assert!(analisar(codigo).is_err());
    }

    #[test]
    fn quantidade_de_argumentos_e_verificada() {
        let codigo = r#"
func a(x: decimal) -> decimal
    return x
end

decimal y = a()
"#;
        assert!(analisar(codigo).is_err());
    }

    #[test]
    fn divisao_por_zero_e_detectada_no_runtime() {
        let codigo = "decimal x = 10 / 0";
        let erro = executar(codigo).expect_err("deve falhar");
        assert_eq!(erro.codigo(), CodigoErro::Runtime);
        assert!(erro.to_string().contains("Divisão por zero"));
    }

    #[test]
    fn modulo_por_zero_e_detectado_no_runtime() {
        let codigo = "decimal x = 10 % 0";
        let erro = executar(codigo).expect_err("deve falhar");
        assert_eq!(erro.codigo(), CodigoErro::Runtime);
        assert!(erro.to_string().contains("Módulo por zero"));
    }

    #[test]
    fn curto_circuito_and_e_preservado() {
        let codigo = r#"
boolean x = false and (10 / 0 > 1)
"#;
        assert!(executar(codigo).is_ok());
    }

    #[test]
    fn curto_circuito_or_e_preservado() {
        let codigo = r#"
boolean x = true or (10 / 0 > 1)
"#;
        assert!(executar(codigo).is_ok());
    }

    #[test]
    fn string_e_decimal_nao_podem_ser_somados() {
        assert!(analisar("decimal x = 10 + \"abc\"").is_err());
    }

    #[test]
    fn atribuicao_com_tipo_errado_e_rejeitada() {
        assert!(analisar("decimal x = 10\nx = \"abc\"").is_err());
    }

    #[test]
    fn variavel_inexistente_e_rejeitada() {
        assert!(analisar("display desconhecida").is_err());
    }

    #[test]
    fn funcao_inexistente_e_rejeitada() {
        assert!(analisar("decimal x = inexistente(1)").is_err());
    }

    #[test]
    fn string_nao_terminada_e_rejeitada() {
        let erro = lex("display \"abc").expect_err("deve falhar");
        assert_eq!(erro.codigo(), CodigoErro::Lexico);
        assert_eq!(erro.posicao().linha, 1);
        assert_eq!(erro.posicao().coluna, 9);
    }

    #[test]
    fn numero_com_dois_pontos_decimais_e_rejeitado() {
        let erro = lex("decimal x = 1.2.3").expect_err("deve falhar");
        assert_eq!(erro.codigo(), CodigoErro::Lexico);
    }

    #[test]
    fn caractere_desconhecido_e_rejeitado() {
        let erro = lex("decimal x = 10 @ 2").expect_err("deve falhar");
        assert_eq!(erro.codigo(), CodigoErro::Lexico);
        assert!(erro.to_string().contains("@"));
    }

    #[test]
    fn sintaxe_truncada_nao_pode_panicar() {
        let resultado = std::panic::catch_unwind(|| {
            let tokens = lex("if true").expect("lexer");
            let mut parser = Parser::novo(tokens);
            parser.analisar()
        });
        assert!(resultado.is_ok());
        assert!(resultado.unwrap().is_err());
    }

    #[test]
    fn parser_com_vetor_de_tokens_vazio_nao_pode_panicar() {
        let resultado = std::panic::catch_unwind(|| {
            let mut parser = Parser::novo(Vec::new());
            parser.analisar()
        });
        assert!(resultado.is_ok());
        assert!(resultado.unwrap().is_err());
    }

    #[test]
    fn return_no_nivel_global_nao_pode_chegar_ao_runtime() {
        let resultado = executar("return 10");
        assert!(resultado.is_err());
    }

    #[test]
    fn recursao_e_limitada() {
        let t = std::thread::Builder::new()
            .stack_size(64 * 1024 * 1024)
            .spawn(recursao_e_limitada_corpo)
            .expect("nao foi possivel criar a thread");
        t.join().expect("o teste da recursao falhou");
    }

    fn recursao_e_limitada_corpo() {
        let codigo = r#"
func loop(x: decimal) -> decimal
    return loop(x + 1)
end

decimal resultado = loop(0)
"#;
        let erro = executar(codigo).expect_err("recursão deve atingir limite");
        assert_eq!(erro.codigo(), CodigoErro::Runtime);
        assert!(erro.to_string().contains("profundidade máxima"));
        assert!(erro.to_string().contains("256"));
    }

    #[test]
    fn operadores_compostos_funcionam() {
        let codigo = r#"
decimal x = 10
x += 5
x -= 2
x *= 2
x /= 2
x %= 5
"#;
        assert!(executar(codigo).is_ok());
    }

    #[test]
    fn retorno_em_if_com_else_garante_retorno() {
        let codigo = r#"
func sinal(x: decimal) -> string
    if x > 0
        return "positivo"
    else
        return "nao positivo"
    end
end
"#;
        assert!(analisar(codigo).is_ok());
    }

    #[test]
    fn retorno_em_if_sem_else_nao_garante_retorno() {
        let codigo = r#"
func sinal(x: decimal) -> string
    if x > 0
        return "positivo"
    end
end
"#;
        assert!(analisar(codigo).is_err());
    }

    #[test]
    fn coluna_de_erro_semantico_e_preservada() {
        let erro = analisar("decimal x = 10\nx = \"texto\"").expect_err("deve falhar");
        assert_eq!(erro.posicao().linha, 2);
        assert!(erro.posicao().coluna >= 1);
    }

    #[test]
    fn funcao_nao_enxerga_local_do_chamador_no_runtime() {
        let codigo = r#"
decimal x = 10
func f() -> decimal
    return x
end
decimal r = 0
if true
    decimal x = 99
    r = f()
end
"#;
        let tokens = lex(codigo).expect("lexer");
        let mut parser = Parser::novo(tokens);
        let programa = parser.analisar().expect("parser");
        let mut sem = AnalisadorSemantico::novo();
        sem.analisar(&programa).expect("semantica");
        let mut runtime = Runtime::novo();
        runtime.executar(&programa).expect("runtime");
        assert_eq!(
            runtime.globais.get("r"),
            Some(&NeoValor::Decimal(Decimal::from(10)))
        );
    }

    #[test]
    fn global_usada_antes_de_declarar_e_rejeitada() {
        let erro = analisar("display total\ndecimal total = 10").expect_err("deve falhar");
        assert_eq!(erro.codigo(), CodigoErro::Semantico);
    }

    #[test]
    fn aspas_escapadas_em_string() {
        let tokens = lex(r#"display "a\"b""#).expect("lexer");
        assert_eq!(tokens[1].texto, "a\"b");
    }

    #[test]
    fn interpolacao_calcula_expressoes() {
        let g = globais_apos(
            r#"
decimal x = 2
string s = "valor {x + 1}!"
"#,
        );
        assert_eq!(g.get("s"), Some(&NeoValor::String("valor 3!".to_string())));
    }

    #[test]
    fn interpolacao_com_variavel_inexistente_e_rejeitada() {
        let erro = analisar(
            r#"
string s = "{inexistente}"
"#,
        )
        .expect_err("deve falhar");
        assert_eq!(erro.codigo(), CodigoErro::Semantico);
    }

    #[test]
    fn erro_dentro_da_interpolacao_aponta_a_linha_certa() {
        let erro = analisar(
            r#"
decimal a = 1
string s = "x {a +}"
"#,
        )
        .expect_err("deve falhar");
        assert_eq!(erro.codigo(), CodigoErro::Sintaxe);
        assert_eq!(erro.posicao().linha, 3);
    }

    fn globais_apos(codigo: &str) -> std::collections::HashMap<String, NeoValor> {
        let tokens = lex(codigo).expect("lexer");
        let mut parser = Parser::novo(tokens);
        let programa = parser.analisar().expect("parser");
        let mut sem = AnalisadorSemantico::novo();
        sem.analisar(&programa).expect("semantica");
        let mut runtime = Runtime::novo();
        runtime.executar(&programa).expect("runtime");
        runtime.globais
    }

    #[test]
    fn variavel_nao_declarada_tem_mensagem_clara() {
        let erro = analisar("display total").expect_err("deve falhar");
        assert_eq!(erro.codigo(), CodigoErro::Semantico);
        assert!(erro.to_string().contains("não foi declarada"));
    }

    #[test]
    fn codigos_dos_erros_lexicos_e_de_sintaxe() {
        assert_eq!(codigo_de("decimal x = 10 @ 2"), "NEO1001");
        assert_eq!(codigo_de("display \"abc"), "NEO1002");
        assert_eq!(codigo_de("decimal x = 1.2.3"), "NEO1003");
        assert_eq!(codigo_de("decimal x = 1 ! 2"), "NEO1004");
        assert_eq!(codigo_de("1 + 2"), "NEO1101");
        assert_eq!(codigo_de("decimal x = "), "NEO1102");
        assert_eq!(codigo_de("if true"), "NEO1103");
        assert_eq!(codigo_de("decimal x"), "NEO1103");
        assert_eq!(codigo_de("x 5"), "NEO1105");
    }

    #[test]
    fn codigos_dos_erros_semanticos_e_de_tipo() {
        assert_eq!(codigo_de("display total"), "NEO2101");
        assert_eq!(codigo_de("decimal x = inexistente(1)"), "NEO2102");
        assert_eq!(codigo_de("decimal x = 10\ndecimal x = 20"), "NEO2104");
        assert_eq!(codigo_de("return 10"), "NEO2105");
        assert_eq!(codigo_de("func a() -> decimal\ndisplay 1\nend"), "NEO2106");
        assert_eq!(codigo_de("decimal x = 1 + \"a\""), "NEO2001");
        assert_eq!(codigo_de("decimal x = \"a\""), "NEO2002");
        assert_eq!(codigo_de("if 1\nend"), "NEO2003");
        assert_eq!(
            codigo_de("func f(a: decimal) -> decimal\nreturn a\nend\ndecimal x = f(\"1\")"),
            "NEO2004"
        );
        assert_eq!(
            codigo_de("func f() -> decimal\nreturn \"a\"\nend"),
            "NEO2005"
        );
        assert_eq!(codigo_de("decimal x = 1 / 0"), "NEO3001");
        assert_eq!(codigo_de("decimal x = 1 % 0"), "NEO3002");
    }

    #[test]
    fn diagnostico_mostra_arquivo_trecho_e_indicador() {
        let fonte = "decimal a = 1\ndisplay total";
        let erro = analisar(fonte).expect_err("deve falhar");
        let texto = crate::diagnostico::formatar(&erro, "exemplo.neo", fonte);
        assert!(texto.contains("erro[NEO2101]"));
        assert!(texto.contains("exemplo.neo:2:9"));
        assert!(texto.contains("2 | display total"));
        assert!(texto.contains("^^^^^"));
        assert!(texto.contains("ajuda:"));
    }

    #[test]
    fn diagnostico_de_tipo_mostra_esperado_e_recebido() {
        let fonte = "decimal x = \"a\"";
        let erro = analisar(fonte).expect_err("deve falhar");
        let texto = crate::diagnostico::formatar(&erro, "t.neo", fonte);
        assert!(texto.contains("esperado: decimal"));
        assert!(texto.contains("recebido: string"));
    }

    #[test]
    fn diagnostico_sem_linha_correspondente_nao_causa_panic() {
        let fonte = "if true";
        let erro = analisar(fonte).expect_err("deve falhar");
        let texto = crate::diagnostico::formatar(&erro, "t.neo", fonte);
        assert!(texto.contains("erro[NEO1103]"));
    }

    #[test]
    fn opcoes_da_linha_de_comando() {
        let args = |v: &[&str]| -> Vec<String> { v.iter().map(|s| s.to_string()).collect() };
        let o =
            crate::cli::ler_opcoes(&args(&["neocobol", "check", "a.neo"])).expect("deve aceitar");
        assert!(!o.executar);
        assert_eq!(o.arquivo.as_deref(), Some("a.neo"));
        let o = crate::cli::ler_opcoes(&args(&["neocobol", "--detalhes", "a.neo"]))
            .expect("deve aceitar");
        assert!(o.executar && o.detalhes);
        assert!(crate::cli::ler_opcoes(&args(&["neocobol", "--xyz"])).is_err());
    }

    fn codigo_de(codigo: &str) -> String {
        let erro = executar(codigo).expect_err("deve falhar");
        erro.para_diagnostico().codigo.to_string()
    }

    #[test]
    fn indicador_aponta_para_o_operador() {
        let fonte = "decimal x = 1 + \"a\"";
        let erro = analisar(fonte).expect_err("deve falhar");
        let texto = crate::diagnostico::formatar(&erro, "t.neo", fonte);
        assert!(texto.contains("t.neo:1:15"));
        assert!(texto.contains(&format!("  | {}^\n", " ".repeat(14))));
    }

    #[test]
    fn erros_md_e_a_tabela_tem_os_mesmos_codigos() {
        let doc = include_str!("../ERROS.md");
        let no_doc: Vec<&str> = doc
            .lines()
            .filter(|l| l.starts_with("| NEO"))
            .filter_map(|l| l.get(2..9))
            .collect();
        for entrada in crate::diagnostico::TABELA.iter() {
            assert!(
                no_doc.contains(&entrada.codigo),
                "falta no ERROS.md: {}",
                entrada.codigo
            );
        }
        for codigo in &no_doc {
            assert!(
                crate::diagnostico::TABELA.iter().any(|e| e.codigo == *codigo),
                "no ERROS.md mas fora da tabela: {}",
                codigo
            );
        }
    }

    #[test]
    fn todo_codigo_usado_existe_na_tabela() {
        let fontes = [include_str!("main.rs"), include_str!("cli.rs")];
        let mut total = 0;
        for fonte in fontes.iter() {
            for codigo in codigos_no_texto(fonte) {
                total += 1;
                assert!(
                    crate::diagnostico::TABELA
                        .iter()
                        .any(|e| e.codigo == codigo),
                    "codigo fora da tabela: {}",
                    codigo
                );
            }
        }
        assert!(total > 30, "poucos codigos encontrados: {}", total);
    }

    #[test]
    fn codigos_da_tabela_sao_unicos() {
        let tabela = crate::diagnostico::TABELA;
        for (i, a) in tabela.iter().enumerate() {
            for b in tabela.iter().skip(i + 1) {
                assert_ne!(a.codigo, b.codigo, "codigo repetido");
            }
        }
    }

    #[test]
    fn aninhamento_excessivo_gera_erro() {
        em_thread_grande(aninhamento_corpo);
    }

    #[test]
    fn entradas_invalidas_nao_causam_panic() {
        em_thread_grande(entradas_invalidas_corpo);
    }

    fn em_thread_grande(corpo: fn()) {
        let t = std::thread::Builder::new()
            .stack_size(64 * 1024 * 1024)
            .spawn(corpo)
            .expect("nao foi possivel criar a thread");
        t.join().expect("o teste falhou dentro da thread");
    }

    fn codigos_no_texto(texto: &str) -> Vec<String> {
        let mut achados = Vec::new();
        for (p, _) in texto.match_indices("\"NEO") {
            if let (Some(codigo), Some(fecha)) = (texto.get(p + 1..p + 8), texto.get(p + 8..p + 9))
            {
                let digitos = codigo[3..].chars().all(|c| c.is_ascii_digit());
                if fecha == "\"" && digitos {
                    achados.push(codigo.to_string());
                }
            }
        }
        achados
    }

    fn aninhamento_corpo() {
        let casos = vec![
            format!("display {}1{}", "(".repeat(5000), ")".repeat(5000)),
            format!("display {}true", "not ".repeat(5000)),
            format!("display {}1", "-".repeat(5000)),
            "if true\n".repeat(5000),
            format!("decimal x = 1{}", " + 1".repeat(2000)),
            format!("display {}", "1 + ".repeat(5000) + "1"),
        ];
        for fonte in casos {
            let erro = analisar(&fonte).expect_err("deve falhar");
            assert_eq!(erro.para_diagnostico().codigo, "NEO1107");
        }
    }

    fn entradas_invalidas_corpo() {
        let mut entradas: Vec<String> = [
            "",
            " ",
            "\n\n\n",
            "\t",
            "\"",
            "{",
            "}",
            "(",
            ")",
            "((((",
            "))))",
            "display \"{\"",
            "display \"}\"",
            "display \"{}\"",
            "display \"{ }\"",
            "display \"{(}\"",
            "display \"{1 +}\"",
            "display \"{{}}\"",
            "func",
            "func f(",
            "func f()",
            "func f() ->",
            "func f() -> decimal",
            "func f(a) -> decimal\nend",
            "if",
            "if true",
            "while",
            "end",
            "else",
            "return",
            "decimal",
            "decimal x",
            "decimal x =",
            "decimal 5 = 1",
            "x =",
            "x +=",
            "x(",
            "x(1",
            "x(1,",
            "x(,)",
            "1 +",
            "+",
            "not",
            "-",
            "display",
            "display (",
            "display )",
            "decimal x = ((1)",
            "decimal x = 1 +* 2",
            "decimal ç = 1",
            "display \"😀 {1}\"",
            "decimal x = 1 @",
            "!",
            "!=",
            "==",
            "->",
            "decimal x = 9999999999999999999999999999999999999999",
            "decimal x = 79228162514264337593543950335 + 1",
            "decimal x = 79228162514264337593543950335 * 2",
            "decimal x = 1\nx /= 0",
            "decimal x = 1\nx %= 0",
            "decimal x = true",
            "boolean b = 1",
            "string s = 1",
            "func f() -> vazio\nreturn 1\nend",
            "func f() -> decimal\nreturn\nend",
            "return 1",
            "func f() -> vazio\nfunc g() -> vazio\nend\nend",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        entradas.push("x".repeat(10_000));
        entradas.push(format!("display {}1{}", "(".repeat(40), ")".repeat(40)));
        entradas.push(format!("decimal x = 1{}", " + 1".repeat(2000)));
        for entrada in entradas {
            let texto = entrada.clone();
            let resultado = std::panic::catch_unwind(move || {
                if let Err(erro) = executar(&texto) {
                    let _ = crate::diagnostico::formatar(&erro, "t.neo", &texto);
                }
            });
            assert!(resultado.is_ok(), "panic com a entrada: {:?}", entrada);
        }
    }

    #[test]
    fn erros_carregam_inicio_e_fim() {
        let casos: Vec<(&str, usize, usize, usize)> = vec![
            ("display total", 1, 9, 14),
            ("decimal x = 10 @ 2", 1, 16, 17),
            ("display \"abc", 1, 9, 13),
            ("decimal x = 1 + \"a\"", 1, 15, 16),
            ("decimal x = inexistente(1)", 1, 13, 24),
            ("decimal x = \"a\"", 1, 13, 16),
            ("decimal x = 1.2.3", 1, 16, 17),
            ("string s = \"ab {total}\"", 1, 17, 22),
            ("decimal x = 1\ndecimal x = 2", 2, 9, 10),
        ];
        for (fonte, linha, coluna, fim) in casos {
            let erro = analisar(fonte).expect_err("deve falhar");
            let pos = erro.posicao();
            assert_eq!(
                (pos.linha, pos.coluna, pos.fim),
                (linha, coluna, fim),
                "fonte: {}",
                fonte
            );
        }
    }

    #[test]
    fn indicador_cobre_o_trecho_do_erro() {
        let fonte = "decimal x = \"a\"";
        let erro = analisar(fonte).expect_err("deve falhar");
        let texto = crate::diagnostico::formatar(&erro, "t.neo", fonte);
        assert!(texto.contains(&format!("  | {}^^^\n", " ".repeat(12))));
    }

    #[test]
    fn codigos_dos_demais_erros() {
        assert_eq!(codigo_de("func f(a: x) -> decimal\nend"), "NEO1104");
        assert_eq!(codigo_de("display \"{1 2}\""), "NEO1106");
        assert_eq!(codigo_de("display \"{@}\""), "NEO1106");
        assert_eq!(
            codigo_de("func f() -> vazio\nend\ndisplay \"{f()}\""),
            "NEO2006"
        );
        assert_eq!(
            codigo_de("func f(a: decimal) -> decimal\nreturn a\nend\ndecimal x = f()"),
            "NEO2103"
        );
        assert_eq!(codigo_de("if true\nfunc f() -> vazio\nend\nend"), "NEO2107");
        assert_eq!(
            codigo_de("func f(x: decimal, x: string) -> vazio\nend"),
            "NEO2104"
        );
        assert_eq!(
            codigo_de("func a() -> vazio\nend\nfunc a() -> vazio\nend"),
            "NEO2104"
        );
        assert_eq!(
            codigo_de("decimal x = 79228162514264337593543950335 + 1"),
            "NEO3003"
        );
    }

    #[test]
    fn return_sem_valor_seguido_de_instrucao_vira_aviso() {
        let fonte = "func f() -> vazio\nreturn\ndisplay 1\nend\nf()";
        assert!(avisos_codigos(fonte).contains(&"NEO4002"));
    }

    #[test]
    fn global_declarada_depois_da_chamada_da_funcao_da_neo3005() {
        let fonte = "func dobro() -> decimal\nreturn taxa * 2\nend\ndecimal r = dobro()\ndecimal taxa = 5\ndisplay r";
        assert_eq!(codigo_de(fonte), "NEO3005");
    }

    #[test]
    fn atribuicao_composta_le_a_variavel_antes_da_chamada() {
        let cabeca = "decimal x = 10\nfunc f() -> decimal\nx = 100\nreturn 1\nend\n";
        let composta = format!("{}x += f()\ndecimal z = 1 / (x - 11)", cabeca);
        let normal = format!("{}x = x + f()\ndecimal z = 1 / (x - 11)", cabeca);
        assert_eq!(codigo_de(&composta), "NEO3001");
        assert_eq!(codigo_de(&normal), "NEO3001");
    }

    #[test]
    fn valor_vazio_usado_como_valor_da_neo2006() {
        let base = "func f() -> vazio\nend\nfunc g() -> vazio\nend\n";
        let usos = [
            "display f()",
            "decimal x = f()",
            "decimal x = 1\nx = f()",
            "if f()\nend",
            "while f()\nend",
            "decimal x = 1 + f()",
            "boolean b = f() == g()",
            "func h(a: decimal) -> decimal\nreturn a\nend\ndecimal x = h(f())",
            "func h() -> decimal\nreturn f()\nend",
        ];
        for uso in usos {
            let programa = format!("{}{}", base, uso);
            assert_eq!(codigo_de(&programa), "NEO2006", "programa: {}", uso);
        }
    }

    #[test]
    fn chamada_de_funcao_vazio_como_instrucao_continua_valida() {
        assert!(analisar("func f() -> vazio\nend\nf()").is_ok());
    }

    #[test]
    fn codigos_de_execucao_sem_analise() {
        assert_eq!(codigo_sem_analise("display x"), "NEO3005");
        assert_eq!(codigo_sem_analise("display f()"), "NEO3006");
        assert_eq!(
            codigo_sem_analise("func f(a: decimal) -> decimal\nreturn a\nend\ndisplay f()"),
            "NEO3007"
        );
        assert_eq!(
            codigo_sem_analise("func f() -> decimal\nreturn \"a\"\nend\ndisplay f()"),
            "NEO3008"
        );
    }

    #[test]
    fn codigo_do_fluxo_de_tokens_vazio() {
        let mut parser = Parser::novo(Vec::new());
        let erro = parser.analisar().expect_err("deve falhar");
        assert_eq!(erro.para_diagnostico().codigo, "NEO1108");
    }

    #[test]
    fn mensagem_de_duplicada_informa_a_linha_anterior() {
        let erro = analisar("decimal x = 1\ndecimal x = 2").expect_err("deve falhar");
        assert!(erro.to_string().contains("já foi declarada na linha 1"));
        let erro =
            analisar("func a() -> vazio\nend\nfunc a() -> vazio\nend").expect_err("deve falhar");
        assert!(erro.to_string().contains("já foi declarada na linha 1"));
    }

    #[test]
    fn opcoes_detalhes_e_check_em_qualquer_ordem() {
        let args = |v: &[&str]| -> Vec<String> { v.iter().map(|s| s.to_string()).collect() };
        let o = crate::cli::ler_opcoes(&args(&["neocobol", "--detalhes", "check", "a.neo"]))
            .expect("deve aceitar");
        assert!(!o.executar && o.detalhes);
        let o = crate::cli::ler_opcoes(&args(&["neocobol", "check", "--detalhes", "a.neo"]))
            .expect("deve aceitar");
        assert!(!o.executar && o.detalhes);
        assert!(crate::cli::ler_opcoes(&args(&["neocobol", "a.neo", "check"])).is_err());
        assert!(crate::cli::ler_opcoes(&args(&["neocobol", "-x"])).is_err());
    }

    #[test]
    fn mutacoes_dos_programas_nao_causam_panic() {
        em_thread_grande(mutacoes_corpo);
    }

    #[test]
    fn sopa_de_tokens_nao_causa_panic() {
        em_thread_grande(sopa_corpo);
    }

    #[test]
    fn cadeia_longa_permitida_executa() {
        em_thread_grande(cadeia_permitida_corpo);
    }

    fn cadeia_permitida_corpo() {
        let fonte = format!("decimal x = 1{}\ndisplay x", " + 1".repeat(900));
        assert!(executar(&fonte).is_ok());
    }

    fn codigo_sem_analise(codigo: &str) -> String {
        let tokens = lex(codigo).expect("lexer");
        let mut parser = Parser::novo(tokens);
        let programa = parser.analisar().expect("parser");
        let mut runtime = Runtime::novo();
        let erro = runtime.executar(&programa).expect_err("deve falhar");
        erro.para_diagnostico().codigo.to_string()
    }

    fn verificar_sem_panic(texto: &str) {
        let copia = texto.to_string();
        let resultado = std::panic::catch_unwind(move || {
            if let Err(erro) = analisar(&copia) {
                let _ = crate::diagnostico::formatar(&erro, "t.neo", &copia);
            }
        });
        assert!(resultado.is_ok(), "panic com a entrada: {:?}", texto);
    }

    fn mutacoes_corpo() {
        let fontes = [
            include_str!("../testes/basico.neo"),
            include_str!("../testes/funcoes.neo"),
            include_str!("../testes/escopo.neo"),
            include_str!("../testes/interpolacao.neo"),
            include_str!("../testes/not_e_comparacao.neo"),
        ];
        let trocas = ["\"", "{", "}", "(", ")", "\n", "#", "\\", "😀", "\0", " "];
        let mut total = 0usize;
        for fonte in fontes.iter() {
            let chars: Vec<char> = fonte.chars().collect();
            for i in 0..=chars.len() {
                let cortado: String = chars[..i].iter().collect();
                verificar_sem_panic(&cortado);
                total += 1;
                if i < chars.len() {
                    let mut sem = chars.clone();
                    sem.remove(i);
                    verificar_sem_panic(&sem.iter().collect::<String>());
                    total += 1;
                    for t in trocas.iter() {
                        let mut copia = chars.clone();
                        copia[i] = t.chars().next().unwrap_or(' ');
                        verificar_sem_panic(&copia.iter().collect::<String>());
                        total += 1;
                    }
                }
            }
        }
        assert!(total > 5000, "poucas mutacoes: {}", total);
    }

    fn sopa_corpo() {
        let vocabulario = [
            "decimal", "string", "boolean", "vazio", "true", "false", "display", "if", "else",
            "end", "while", "func", "return", "and", "or", "not", "x", "y", "f", "1", "2.5",
            "\"a\"", "\"{x}\"", "+", "-", "*", "/", "%", "=", "==", "!=", ">", "<", ">=", "<=",
            "+=", "(", ")", ",", ":", "->", "\n", "#", "{", "}", "@", "!",
        ];
        let mut estado: u64 = 0x2545F4914F6CDD1D;
        let mut proximo = move || {
            estado ^= estado << 13;
            estado ^= estado >> 7;
            estado ^= estado << 17;
            estado
        };
        for _ in 0..4000 {
            let tamanho = (proximo() % 40) as usize + 1;
            let mut fonte = String::new();
            for _ in 0..tamanho {
                let indice = (proximo() % vocabulario.len() as u64) as usize;
                fonte.push_str(vocabulario[indice]);
                fonte.push(' ');
            }
            verificar_sem_panic(&fonte);
        }
    }

    #[test]
    fn diagnosticos_completos_de_cada_codigo() {
        em_thread_grande(diagnosticos_completos_corpo);
    }

    fn verificar_formato(erro: &NeoErro, fonte: &str, esperado: &str) {
        let d = erro.para_diagnostico();
        assert_eq!(d.codigo, esperado, "fonte: {}", fonte);
        let entrada = crate::diagnostico::TABELA
            .iter()
            .find(|e| e.codigo == esperado)
            .expect("codigo fora da tabela");
        let texto = crate::diagnostico::formatar(erro, "t.neo", fonte);
        assert!(
            texto.contains(&format!("erro[{}]: {}", esperado, entrada.titulo)),
            "titulo em {}",
            esperado
        );
        assert!(
            texto.contains(&format!("t.neo:{}:{}", d.pos.linha, d.pos.coluna)),
            "posicao em {}",
            esperado
        );
        assert!(texto.contains(&d.mensagem), "mensagem em {}", esperado);
        if let Some(ajuda) = entrada.ajuda {
            assert!(
                texto.contains(&format!("ajuda: {}", ajuda)),
                "ajuda em {}",
                esperado
            );
        }
        if d.pos.linha >= 1 {
            if let Some(linha) = fonte.lines().nth(d.pos.linha - 1) {
                assert!(texto.contains(linha), "trecho em {}", esperado);
                assert!(texto.contains('^'), "indicador em {}", esperado);
            }
        }
    }

    fn erro_sem_analise(codigo: &str) -> NeoErro {
        let tokens = lex(codigo).expect("lexer");
        let mut parser = Parser::novo(tokens);
        let programa = parser.analisar().expect("parser");
        let mut runtime = Runtime::novo();
        runtime.executar(&programa).expect_err("deve falhar")
    }

    fn diagnosticos_completos_corpo() {
        let profundo = format!("display {}1{}", "(".repeat(300), ")".repeat(300));
        let casos: Vec<(String, &str)> = vec![
            ("decimal x = 10 @ 2".to_string(), "NEO1001"),
            ("display \"abc".to_string(), "NEO1002"),
            ("decimal x = 1.2.3".to_string(), "NEO1003"),
            ("decimal x = 1 ! 2".to_string(), "NEO1004"),
            ("1 + 2".to_string(), "NEO1101"),
            ("decimal x = ".to_string(), "NEO1102"),
            ("if true".to_string(), "NEO1103"),
            ("func f(a: x) -> decimal\nend".to_string(), "NEO1104"),
            ("x 5".to_string(), "NEO1105"),
            ("display \"{1 2}\"".to_string(), "NEO1106"),
            (profundo, "NEO1107"),
            ("decimal x = 1 + \"a\"".to_string(), "NEO2001"),
            ("decimal x = \"a\"".to_string(), "NEO2002"),
            ("if 1\nend".to_string(), "NEO2003"),
            ("func f(a: decimal) -> decimal\nreturn a\nend\ndecimal x = f(\"1\")".to_string(), "NEO2004"),
            ("func f() -> decimal\nreturn \"a\"\nend".to_string(), "NEO2005"),
            ("func f() -> vazio\nend\ndisplay \"{f()}\"".to_string(), "NEO2006"),
            ("display total".to_string(), "NEO2101"),
            ("decimal x = inexistente(1)".to_string(), "NEO2102"),
            ("func f(a: decimal) -> decimal\nreturn a\nend\ndecimal x = f()".to_string(), "NEO2103"),
            ("decimal x = 10\ndecimal x = 20".to_string(), "NEO2104"),
            ("return 10".to_string(), "NEO2105"),
            ("func a() -> decimal\ndisplay 1\nend".to_string(), "NEO2106"),
            ("if true\nfunc f() -> vazio\nend\nend".to_string(), "NEO2107"),
            ("decimal x = 1 / 0".to_string(), "NEO3001"),
            ("decimal x = 1 % 0".to_string(), "NEO3002"),
            ("decimal x = 79228162514264337593543950335 + 1".to_string(), "NEO3003"),
            ("func loop(x: decimal) -> decimal\n    return loop(x + 1)\nend\ndecimal r = loop(0)".to_string(), "NEO3004"),
        ];
        let mut testados: Vec<&str> = Vec::new();
        for (fonte, codigo) in casos {
            let erro = executar(&fonte).expect_err("deve falhar");
            verificar_formato(&erro, &fonte, codigo);
            testados.push(codigo);
        }
        let sem_analise = vec![
            ("display x", "NEO3005"),
            ("display f()", "NEO3006"),
            ("func f(a: decimal) -> decimal\nreturn a\nend\ndisplay f()", "NEO3007"),
            ("func f() -> decimal\nreturn \"a\"\nend\ndisplay f()", "NEO3008"),
        ];
        for (fonte, codigo) in sem_analise {
            let erro = erro_sem_analise(fonte);
            verificar_formato(&erro, fonte, codigo);
            testados.push(codigo);
        }
        let mut parser = Parser::novo(Vec::new());
        let erro = parser.analisar().expect_err("deve falhar");
        verificar_formato(&erro, "", "NEO1108");
        testados.push("NEO1108");

        // NEO3009 é testado em tests/cli.rs. NEO2108 e NEO3010 são defesas internas.
        // Os avisos NEO4xxx têm testes próprios (avisos e JSON).
        let internos = ["NEO2108", "NEO3009", "NEO3010", "NEO4001", "NEO4002", "NEO4003"];
        for entrada in crate::diagnostico::TABELA.iter() {
            if internos.contains(&entrada.codigo) {
                continue;
            }
            assert!(
                testados.contains(&entrada.codigo),
                "codigo sem teste de formato: {}",
                entrada.codigo
            );
        }
    }

    #[test]
    fn variavel_nao_usada_gera_aviso() {
        assert_eq!(avisos_codigos("decimal x = 1"), vec!["NEO4001"]);
    }

    #[test]
    fn atribuir_nao_conta_como_uso() {
        assert_eq!(
            avisos_codigos("decimal x = 1\nx = 2\nx += 3"),
            vec!["NEO4001"]
        );
    }

    #[test]
    fn leitura_conta_como_uso() {
        assert!(avisos_codigos("decimal x = 1\ndisplay x").is_empty());
        assert!(avisos_codigos("decimal x = 1\ndisplay \"{x}\"").is_empty());
        assert!(
            avisos_codigos("decimal x = 1\nfunc f() -> decimal\nreturn x\nend\ndisplay f()")
                .is_empty()
        );
    }

    #[test]
    fn parametros_nao_geram_aviso_mas_locais_sim() {
        assert!(
            avisos_codigos("func f(a: decimal) -> decimal\nreturn 1\nend\ndisplay f(1)")
                .is_empty()
        );
        assert_eq!(
            avisos_codigos("func f() -> decimal\ndecimal y = 2\nreturn 1\nend\ndisplay f()"),
            vec!["NEO4001"]
        );
        assert_eq!(
            avisos_codigos("if true\ndecimal y = 1\nend"),
            vec!["NEO4001"]
        );
    }

    #[test]
    fn codigo_inalcancavel_gera_aviso() {
        assert_eq!(
            avisos_codigos("func f() -> decimal\nreturn 1\ndisplay 2\nend\ndisplay f()"),
            vec!["NEO4002"]
        );
        let com_else = "func f(x: decimal) -> decimal\nif x > 0\nreturn 1\nelse\nreturn 2\nend\ndisplay 3\nend\ndisplay f(1)";
        assert_eq!(avisos_codigos(com_else), vec!["NEO4002"]);
        let sem_else = "func f(x: decimal) -> decimal\nif x > 0\nreturn 1\nend\nreturn 2\nend\ndisplay f(1)";
        assert!(avisos_codigos(sem_else).is_empty());
    }

    #[test]
    fn valor_descartado_gera_aviso() {
        assert_eq!(
            avisos_codigos("func f() -> decimal\nreturn 1\nend\nf()"),
            vec!["NEO4003"]
        );
        assert!(avisos_codigos("func g() -> vazio\ndisplay 1\nend\ng()").is_empty());
    }

    #[test]
    fn aviso_aparece_formatado_como_aviso() {
        let fonte = "decimal x = 1";
        let tokens = lex(fonte).expect("lexer");
        let mut parser = Parser::novo(tokens);
        let programa = parser.analisar().expect("parser");
        let encontrados = crate::avisos::analisar(&programa);
        assert_eq!(encontrados.len(), 1);
        let texto = crate::diagnostico::formatar_diagnostico(&encontrados[0], "t.neo", fonte);
        assert!(texto.contains("aviso[NEO4001]: Variável não utilizada"));
        assert!(texto.contains("t.neo:1:9"));
        assert!(texto.contains("1 | decimal x = 1"));
        assert!(texto.contains("ajuda:"));
        assert!(!texto.contains("erro["));
    }

    #[test]
    fn json_mostra_os_campos_do_diagnostico() {
        let d = crate::diagnostico::Diagnostico::aviso(
            "NEO4001",
            Posicao::nova(1, 9).ate(10),
            "msg".to_string(),
        );
        let texto = crate::json::para_json("a.neo", "0.6.1", &[d]);
        assert!(texto.contains("\"arquivo\": \"a.neo\""));
        assert!(texto.contains("\"codigo\": \"NEO4001\""));
        assert!(texto.contains("\"severidade\": \"aviso\""));
        assert!(texto.contains("\"linha\": 1, \"coluna\": 9, \"coluna_fim\": 10"));
        assert!(texto.contains("\"esperado\": null"));
        assert!(texto.contains("\"resumo\": { \"erros\": 0, \"avisos\": 1 }"));
    }

    #[test]
    fn json_escapa_aspas_barras_e_quebras_de_linha() {
        let d = crate::diagnostico::Diagnostico::aviso(
            "NEO4001",
            Posicao::nova(1, 1),
            "a \"b\" \\ \n c".to_string(),
        );
        let texto = crate::json::para_json("a.neo", "0.6.1", &[d]);
        assert!(texto.contains("a \\\"b\\\" \\\\ \\n c"));
    }

    #[test]
    fn json_sem_diagnosticos() {
        let texto = crate::json::para_json("a.neo", "0.6.1", &[]);
        assert!(texto.contains("\"diagnosticos\": [],"));
        assert!(texto.contains("\"resumo\": { \"erros\": 0, \"avisos\": 0 }"));
    }

    #[test]
    fn opcoes_de_avisos_e_formato() {
        let args = |v: &[&str]| -> Vec<String> { v.iter().map(|s| s.to_string()).collect() };
        let o = crate::cli::ler_opcoes(&args(&[
            "neocobol",
            "check",
            "--sem-avisos",
            "--formato",
            "json",
            "a.neo",
        ]))
        .expect("deve aceitar");
        assert!(o.sem_avisos && o.json && !o.executar);
        let o = crate::cli::ler_opcoes(&args(&["neocobol", "--formato=json", "check", "a.neo"]))
            .expect("deve aceitar");
        assert!(o.json);
        let o = crate::cli::ler_opcoes(&args(&["neocobol", "--formato", "texto", "a.neo"]))
            .expect("deve aceitar");
        assert!(!o.json);
        assert!(crate::cli::ler_opcoes(&args(&["neocobol", "--formato"])).is_err());
        assert!(crate::cli::ler_opcoes(&args(&["neocobol", "--formato", "xml", "a.neo"])).is_err());
    }

    fn avisos_codigos(fonte: &str) -> Vec<&'static str> {
        let tokens = lex(fonte).expect("lexer");
        let mut parser = Parser::novo(tokens);
        let programa = parser.analisar().expect("parser");
        let mut sem = AnalisadorSemantico::novo();
        sem.analisar(&programa).expect("semantica");
        crate::avisos::analisar(&programa)
            .iter()
            .map(|d| d.codigo)
            .collect()
    }

    #[test]
    fn varios_erros_semanticos_aparecem_juntos() {
        let fonte = "decimal a = \"x\"\ndisplay total\ndecimal b = 1 + \"y\"";
        assert_eq!(
            so_codigos_e_linhas(fonte),
            vec![("NEO2002", 1), ("NEO2101", 2), ("NEO2001", 3)]
        );
    }

    #[test]
    fn declaracao_com_erro_nao_gera_erro_em_cascata() {
        let erros = erros_semanticos("decimal a = \"x\"\ndisplay a");
        assert_eq!(erros.len(), 1);
        assert_eq!(erros[0].0, "NEO2002");
    }

    #[test]
    fn erros_em_funcoes_e_no_codigo_principal() {
        let fonte = "func f() -> decimal\n    decimal a = \"x\"\n    return a\nend\ndisplay total";
        assert_eq!(
            so_codigos_e_linhas(fonte),
            vec![("NEO2002", 2), ("NEO2101", 5)]
        );
    }

    #[test]
    fn erros_em_blocos_continuam() {
        let fonte = "if true\n    display a\n    display b\nend";
        assert_eq!(
            so_codigos_e_linhas(fonte),
            vec![("NEO2101", 2), ("NEO2101", 3)]
        );
    }

    #[test]
    fn condicao_invalida_nao_impede_analisar_o_bloco() {
        let fonte = "if 1\n    display total\nend";
        assert_eq!(
            so_codigos_e_linhas(fonte),
            vec![("NEO2003", 1), ("NEO2101", 2)]
        );
    }

    #[test]
    fn duplicada_e_outro_erro_juntos() {
        let fonte = "decimal x = 1\ndecimal x = 2\ndisplay total";
        assert_eq!(
            so_codigos_e_linhas(fonte),
            vec![("NEO2104", 2), ("NEO2101", 3)]
        );
    }

    #[test]
    fn analisar_continua_devolvendo_o_primeiro_erro() {
        let erro = analisar("decimal a = \"x\"\ndisplay total").expect_err("deve falhar");
        assert_eq!(erro.para_diagnostico().codigo, "NEO2002");
    }

    #[test]
    fn sugere_variavel_parecida() {
        for escrito in ["totl", "toatl", "Total"] {
            let fonte = format!("decimal total = 1\ndisplay {}", escrito);
            let erros = erros_semanticos(&fonte);
            assert_eq!(erros.len(), 1, "fonte: {}", fonte);
            assert_eq!(erros[0].2.as_deref(), Some("total"), "fonte: {}", fonte);
        }
    }

    #[test]
    fn sugere_funcao_parecida() {
        let fonte = "func somar(a: decimal, b: decimal) -> decimal\n    return a + b\nend\ndisplay sumar(1, 2)";
        let erros = erros_semanticos(fonte);
        assert_eq!(erros.len(), 1);
        assert_eq!(erros[0].0, "NEO2102");
        assert_eq!(erros[0].2.as_deref(), Some("somar"));
    }

    #[test]
    fn sugere_variavel_local_dentro_de_funcao() {
        let fonte = "func f(preco: decimal) -> decimal\n    return prec\nend\ndisplay f(1)";
        let erros = erros_semanticos(fonte);
        assert_eq!(erros.len(), 1);
        assert_eq!(erros[0].0, "NEO2101");
        assert_eq!(erros[0].2.as_deref(), Some("preco"));
    }

    #[test]
    fn nao_sugere_quando_nada_parece() {
        let erros = erros_semanticos("decimal total = 1\ndisplay xyz");
        assert_eq!(erros.len(), 1);
        assert_eq!(erros[0].2, None);
    }

    #[test]
    fn sugere_palavra_da_linguagem() {
        for (fonte, esperado) in [
            ("dysplay \"oi\"", "display"),
            ("whle x > 1", "while"),
            ("fnc f()", "func"),
        ] {
            let leitura = ler_programa(fonte);
            assert_eq!(leitura.erros.len(), 1, "fonte: {}", fonte);
            assert_eq!(leitura.erros[0].1.as_deref(), Some(esperado), "fonte: {}", fonte);
        }
        assert_eq!(sugerir_palavra("display"), None);
        assert_eq!(sugerir_palavra("xyz"), None);
        assert_eq!(sugerir_palavra("cont"), None);
    }

    #[test]
    fn distancia_entre_palavras() {
        assert_eq!(distancia("", "abc"), 3);
        assert_eq!(distancia("total", "total"), 0);
        assert_eq!(distancia("totl", "total"), 1);
        assert_eq!(distancia("toatl", "total"), 1);
        assert_eq!(distancia("kitten", "sitting"), 3);
    }

    fn erros_semanticos(fonte: &str) -> Vec<(&'static str, usize, Option<String>)> {
        let leitura = ler_programa(fonte);
        assert!(
            leitura.erros.is_empty(),
            "erro de leitura: {:?}",
            leitura.erros.first()
        );
        verificar_programa(&leitura.programa)
            .iter()
            .map(|(e, s)| (e.para_diagnostico().codigo, e.posicao().linha, s.clone()))
            .collect()
    }

    fn so_codigos_e_linhas(fonte: &str) -> Vec<(&'static str, usize)> {
        erros_semanticos(fonte)
            .iter()
            .map(|(c, l, _)| (*c, *l))
            .collect()
    }

    #[test]
    fn sugestao_de_palavra_aponta_para_o_nome() {
        let leitura = ler_programa("dysplay \"oi\"");
        assert_eq!(leitura.erros.len(), 1);
        let pos = leitura.erros[0].0.posicao();
        assert_eq!((pos.linha, pos.coluna, pos.fim), (1, 1, 8));
        let leitura = ler_programa("x 5");
        let pos = leitura.erros[0].0.posicao();
        assert_eq!((pos.linha, pos.coluna), (1, 3));
    }

    #[test]
    fn lexer_acha_varios_erros_e_continua() {
        let (tokens, erros) = lex_tudo("decimal a = 1 @ 2\n\"abc\ndecimal b = 1.2.3");
        let codigos: Vec<&str> = erros.iter().map(|e| e.para_diagnostico().codigo).collect();
        assert_eq!(codigos, vec!["NEO1001", "NEO1002", "NEO1003"]);
        assert_eq!(tokens.last().map(|t| t.kind.clone()), Some(TokenKind::Fim));
    }

    #[test]
    fn lexer_nao_perde_os_tokens_validos() {
        let (tokens, erros) = lex_tudo("1 @ 2");
        assert_eq!(erros.len(), 1);
        let kinds: Vec<TokenKind> = tokens.iter().map(|t| t.kind.clone()).collect();
        assert_eq!(
            kinds,
            vec![TokenKind::Numero, TokenKind::Numero, TokenKind::Fim]
        );
    }

    #[test]
    fn lexer_limita_a_quantidade_de_erros() {
        let (_, erros) = lex_tudo(&"@".repeat(5000));
        assert_eq!(erros.len(), MAX_ERROS_LEXICOS);
    }

    #[test]
    fn leitura_com_erro_lexico_nao_roda_o_parser() {
        let leitura = ler_programa("display \"abc\nx 5");
        assert!(!leitura.lexico_ok);
        assert_eq!(codigos_e_linhas(&leitura.erros), vec![("NEO1002", 1)]);
    }

    #[test]
    fn parser_se_recupera_e_acha_varios_erros() {
        let leitura = ler_programa("decimal a =\ndisplay total\nx 5\ndecimal b = 2");
        assert_eq!(
            codigos_e_linhas(&leitura.erros),
            vec![("NEO1102", 2), ("NEO1105", 3)]
        );
    }

    #[test]
    fn parser_se_recupera_dentro_de_blocos() {
        let leitura = ler_programa("if true\n    x 5\n    y 6\nend\ndisplay 3");
        assert_eq!(
            codigos_e_linhas(&leitura.erros),
            vec![("NEO1105", 2), ("NEO1105", 3)]
        );
    }

    #[test]
    fn end_solto_depois_de_um_erro_nao_gera_erro_em_cascata() {
        let leitura = ler_programa("if (1 +\n    display 1\nend\ndisplay 2");
        assert_eq!(codigos_e_linhas(&leitura.erros), vec![("NEO1102", 2)]);
    }

    #[test]
    fn aninhamento_profundo_gera_um_erro_so() {
        em_thread_grande(aninhamento_unico_corpo);
    }

    fn aninhamento_unico_corpo() {
        let leitura = ler_programa(&"if true\n".repeat(5000));
        assert_eq!(leitura.erros.len(), 1);
        assert_eq!(leitura.erros[0].0.para_diagnostico().codigo, "NEO1107");
        let fonte = format!("display {}1{}", "(".repeat(5000), ")".repeat(5000));
        let leitura = ler_programa(&fonte);
        assert_eq!(leitura.erros.len(), 1);
        assert_eq!(leitura.erros[0].0.para_diagnostico().codigo, "NEO1107");
    }

    #[test]
    fn so_o_primeiro_erro_de_cada_linha_e_mostrado() {
        let erro = |linha: usize, codigo: &'static str| NeoErro::Sintaxe {
            pos: Posicao::nova(linha, 1),
            codigo,
            mensagem: "x".to_string(),
        };
        let achados = vec![
            (erro(1, "NEO1101"), None),
            (erro(1, "NEO1102"), None),
            (erro(2, "NEO1103"), None),
        ];
        assert_eq!(
            codigos_e_linhas(&um_por_linha(achados)),
            vec![("NEO1101", 1), ("NEO1103", 2)]
        );
    }

    fn codigos_e_linhas(achados: &[Achado]) -> Vec<(&'static str, usize)> {
        achados
            .iter()
            .map(|(e, _)| {
                let d = e.para_diagnostico();
                (d.codigo, d.pos.linha)
            })
            .collect()
    }

    #[test]
    fn escopos_de_blocos_nao_vazam() {
        let codigo = r#"
if true
    decimal interno = 10
end
display interno
"#;
        assert!(analisar(codigo).is_err());
    }
}
