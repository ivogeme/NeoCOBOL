// ================================================================
// Avisos da NeoCOBOL (NEO4xxx): problemas que não impedem a execução.
// 0.6.1
// ================================================================

use std::collections::HashMap;

use crate::diagnostico::{Diagnostico, Posicao};
use crate::{Expr, Expressao, Instrucao, ParteTexto, Tipo};

struct Variavel {
    nome: String,
    pos: Posicao,
    usada: bool,
}

struct Analise {
    globais: Vec<Variavel>,
    escopos: Vec<Vec<Variavel>>,
    retornos: HashMap<String, Tipo>,
    avisos: Vec<Diagnostico>,
}

pub fn analisar(programa: &[Instrucao]) -> Vec<Diagnostico> {
    let mut analise = Analise {
        globais: Vec::new(),
        escopos: Vec::new(),
        retornos: HashMap::new(),
        avisos: Vec::new(),
    };

    // Funções e variáveis globais são registradas primeiro: as funções
    // podem usar globais declaradas em qualquer ponto do programa.
    for instrucao in programa {
        match instrucao {
            Instrucao::Funcao { nome, retorno, .. } => {
                analise.retornos.insert(nome.clone(), retorno.clone());
            }
            Instrucao::Declarar { nome, pos, .. } => analise.globais.push(Variavel {
                nome: nome.clone(),
                pos: *pos,
                usada: false,
            }),
            _ => {}
        }
    }

    for instrucao in programa {
        if let Instrucao::Funcao {
            parametros, bloco, ..
        } = instrucao
        {
            let parametros_como_variaveis = parametros
                .iter()
                .map(|p| Variavel {
                    nome: p.nome.clone(),
                    pos: p.pos,
                    usada: true,
                })
                .collect();
            analise.escopos.push(parametros_como_variaveis);
            analise.lista(bloco);
            analise.fechar_escopo();
        }
    }

    for instrucao in programa {
        if !matches!(instrucao, Instrucao::Funcao { .. }) {
            analise.instrucao(instrucao);
        }
    }

    let globais_sem_uso: Vec<Diagnostico> = analise
        .globais
        .iter()
        .filter(|v| !v.usada)
        .map(aviso_de_variavel)
        .collect();
    analise.avisos.extend(globais_sem_uso);

    analise.avisos.sort_by_key(|d| (d.pos.linha, d.pos.coluna));
    analise.avisos
}

fn aviso_de_variavel(v: &Variavel) -> Diagnostico {
    Diagnostico::aviso(
        "NEO4001",
        v.pos,
        format!(
            "A variável '{}' é declarada, mas o valor dela nunca é usado.",
            v.nome
        ),
    )
}

fn garante_retorno(instrucao: &Instrucao) -> bool {
    match instrucao {
        Instrucao::Return { .. } => true,
        Instrucao::If {
            verdadeiro, falso, ..
        } => {
            !falso.is_empty()
                && crate::bloco_garante_retorno(verdadeiro)
                && crate::bloco_garante_retorno(falso)
        }
        _ => false,
    }
}

impl Analise {
    fn lista(&mut self, instrucoes: &[Instrucao]) {
        let mut terminou = false;
        let mut avisado = false;
        for instrucao in instrucoes {
            if terminou && !avisado {
                self.avisos.push(Diagnostico::aviso(
                    "NEO4002",
                    instrucao.pos(),
                    "Esta instrução nunca será executada, porque vem depois de um 'return'."
                        .to_string(),
                ));
                avisado = true;
            }
            self.instrucao(instrucao);
            if garante_retorno(instrucao) {
                terminou = true;
            }
        }
    }

    fn escopo_de_bloco(&mut self, instrucoes: &[Instrucao]) {
        self.escopos.push(Vec::new());
        self.lista(instrucoes);
        self.fechar_escopo();
    }

    fn fechar_escopo(&mut self) {
        if let Some(escopo) = self.escopos.pop() {
            for v in escopo {
                if !v.usada {
                    self.avisos.push(aviso_de_variavel(&v));
                }
            }
        }
    }

    fn instrucao(&mut self, instrucao: &Instrucao) {
        match instrucao {
            Instrucao::Declarar {
                nome, valor, pos, ..
            } => {
                self.expressao(valor);
                // No nível principal, a variável global já foi registrada no começo.
                if let Some(escopo) = self.escopos.last_mut() {
                    escopo.push(Variavel {
                        nome: nome.clone(),
                        pos: *pos,
                        usada: false,
                    });
                }
            }
            Instrucao::Atribuir { valor, .. } => {
                // Atribuir um valor novo não conta como uso da variável.
                self.expressao(valor);
            }
            Instrucao::Display { valor, .. } => self.expressao(valor),
            Instrucao::Expressao { valor, pos } => {
                self.expressao(valor);
                if let Expressao::Chamada { nome, .. } = &valor.kind {
                    if let Some(retorno) = self.retornos.get(nome) {
                        if *retorno != Tipo::Vazio {
                            self.avisos.push(Diagnostico::aviso(
                                "NEO4003",
                                *pos,
                                format!("O valor devolvido por '{}' é descartado.", nome),
                            ));
                        }
                    }
                }
            }
            Instrucao::If {
                condicao,
                verdadeiro,
                falso,
                ..
            } => {
                self.expressao(condicao);
                self.escopo_de_bloco(verdadeiro);
                self.escopo_de_bloco(falso);
            }
            Instrucao::While {
                condicao, bloco, ..
            } => {
                self.expressao(condicao);
                self.escopo_de_bloco(bloco);
            }
            Instrucao::Return { valor, .. } => {
                if let Some(v) = valor {
                    self.expressao(v);
                }
            }
            Instrucao::Funcao { .. } => {}
        }
    }

    fn expressao(&mut self, expr: &Expr) {
        match &expr.kind {
            Expressao::Variavel(nome) => self.usar(nome),
            Expressao::Interpolada(partes) => {
                for parte in partes {
                    if let ParteTexto::Valor(e) = parte {
                        self.expressao(e);
                    }
                }
            }
            Expressao::Soma(a, b)
            | Expressao::Subtracao(a, b)
            | Expressao::Multiplicacao(a, b)
            | Expressao::Divisao(a, b)
            | Expressao::Modulo(a, b)
            | Expressao::Maior(a, b)
            | Expressao::Menor(a, b)
            | Expressao::MaiorIgual(a, b)
            | Expressao::MenorIgual(a, b)
            | Expressao::Igual(a, b)
            | Expressao::Diferente(a, b)
            | Expressao::And(a, b)
            | Expressao::Or(a, b) => {
                self.expressao(a);
                self.expressao(b);
            }
            Expressao::Negativo(a) | Expressao::Not(a) => self.expressao(a),
            Expressao::Chamada { argumentos, .. } => {
                for argumento in argumentos {
                    self.expressao(argumento);
                }
            }
            Expressao::Decimal(_) | Expressao::String(_) | Expressao::Boolean(_) => {}
        }
    }

    fn usar(&mut self, nome: &str) {
        for escopo in self.escopos.iter_mut().rev() {
            if let Some(v) = escopo.iter_mut().rev().find(|v| v.nome == nome) {
                v.usada = true;
                return;
            }
        }
        if let Some(v) = self.globais.iter_mut().find(|v| v.nome == nome) {
            v.usada = true;
        }
    }
}
