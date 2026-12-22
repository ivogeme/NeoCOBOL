// ================================================================
// Linha de comando da NeoCOBOL.
// ================================================================

use std::fs;

use crate::diagnostico::{self, Diagnostico, NeoErro, Posicao, Severidade};
use crate::{Runtime, avisos, json, ler_programa, verificar_programa};

pub const VERSAO: &str = "0.6.1.1";

// O interpretador roda numa thread com pilha grande, para que programas
// profundos (recursão, expressões aninhadas) não estourem a pilha comum.
const PILHA_DO_INTERPRETADOR: usize = 256 * 1024 * 1024;

pub struct Opcoes {
    pub arquivo: Option<String>,
    pub executar: bool,
    pub detalhes: bool,
    pub ajuda: bool,
    pub versao: bool,
    pub sem_avisos: bool,
    pub json: bool,
}

fn ler_formato(valor: &str) -> Result<bool, String> {
    match valor {
        "json" => Ok(true),
        "texto" => Ok(false),
        outro => Err(format!(
            "Formato desconhecido: {}. Use texto ou json.",
            outro
        )),
    }
}

pub fn ler_opcoes(argumentos: &[String]) -> Result<Opcoes, String> {
    let mut opcoes = Opcoes {
        arquivo: None,
        executar: true,
        detalhes: false,
        ajuda: false,
        versao: false,
        sem_avisos: false,
        json: false,
    };
    let mut comando_lido = false;
    let mut i = 1;
    while i < argumentos.len() {
        match argumentos[i].as_str() {
            "check" if !comando_lido && opcoes.arquivo.is_none() => {
                opcoes.executar = false;
                comando_lido = true;
            }
            "--detalhes" => opcoes.detalhes = true,
            "--sem-avisos" => opcoes.sem_avisos = true,
            "--formato" => {
                i += 1;
                match argumentos.get(i) {
                    Some(valor) => opcoes.json = ler_formato(valor)?,
                    None => {
                        return Err(
                            "A opção --formato precisa de um valor (texto ou json).".to_string()
                        );
                    }
                }
            }
            "--ajuda" | "-h" => opcoes.ajuda = true,
            "--versao" | "-v" => opcoes.versao = true,
            outro if outro.starts_with("--formato=") => {
                opcoes.json = ler_formato(&outro["--formato=".len()..])?;
            }
            outro if outro.starts_with('-') => {
                return Err(format!("Opção desconhecida: {}", outro));
            }
            outro => {
                if opcoes.arquivo.is_some() {
                    return Err(format!("Argumento inesperado: {}", outro));
                }
                opcoes.arquivo = Some(outro.to_string());
            }
        }
        i += 1;
    }
    Ok(opcoes)
}

fn contar(diagnosticos: &[Diagnostico]) -> (usize, usize) {
    let erros = diagnosticos
        .iter()
        .filter(|d| d.severidade == Severidade::Erro)
        .count();
    (erros, diagnosticos.len() - erros)
}

fn resumo(erros: usize, avisos: usize) -> String {
    let erros_txt = if erros == 1 {
        "1 erro".to_string()
    } else {
        format!("{} erros", erros)
    };
    let avisos_txt = if avisos == 1 {
        "1 aviso".to_string()
    } else {
        format!("{} avisos", avisos)
    };
    match (erros, avisos) {
        (_, 0) => format!("{}.", erros_txt),
        (0, _) => format!("{}.", avisos_txt),
        _ => format!("{} e {}.", erros_txt, avisos_txt),
    }
}

const MAXIMO_MOSTRADO: usize = 20;

fn mostrar_texto(caminho: &str, fonte: &str, diagnosticos: &[Diagnostico]) {
    for (i, d) in diagnosticos.iter().take(MAXIMO_MOSTRADO).enumerate() {
        if i > 0 {
            eprintln!();
        }
        eprint!("{}", diagnostico::formatar_diagnostico(d, caminho, fonte));
    }
    if diagnosticos.len() > MAXIMO_MOSTRADO {
        eprintln!(
            "\n... e mais {} diagnósticos não mostrados.",
            diagnosticos.len() - MAXIMO_MOSTRADO
        );
    }
    if diagnosticos.len() > 1 {
        let (erros, avisos) = contar(diagnosticos);
        eprintln!("\n{}", resumo(erros, avisos));
    }
}

fn processar_arquivo(caminho: &str, opcoes: &Opcoes) -> i32 {
    let codigo = match fs::read_to_string(caminho) {
        Ok(codigo) => codigo,
        Err(erro) => {
            let falha = NeoErro::Runtime {
                pos: Posicao::nova(1, 1),
                codigo: "NEO3009",
                mensagem: format!("Não foi possível abrir '{}': {}", caminho, erro),
            };
            let diagnosticos = vec![falha.para_diagnostico()];
            if opcoes.json {
                print!("{}", json::para_json(caminho, VERSAO, &diagnosticos));
            } else {
                mostrar_texto(caminho, "", &diagnosticos);
            }
            return 1;
        }
    };

    let detalhes = opcoes.detalhes && !opcoes.json;
    if detalhes {
        println!("NeoCOBOL {}", VERSAO);
        println!("Compilando: {}", caminho);
    }

    let leitura = ler_programa(&codigo);
    if detalhes && leitura.lexico_ok {
        println!("Lexer: {} tokens.", leitura.tokens);
    }
    if detalhes && leitura.erros.is_empty() {
        println!("Parser: AST construída.");
    }

    let mut diagnosticos: Vec<Diagnostico> = leitura
        .erros
        .iter()
        .map(|(e, s)| e.com_sugestao(s.clone()))
        .collect();

    let mut valido = false;
    if leitura.erros.is_empty() {
        let erros_semanticos = verificar_programa(&leitura.programa);
        if erros_semanticos.is_empty() {
            valido = true;
            if detalhes {
                println!("Semântica: programa válido.");
            }
        }
        diagnosticos.extend(erros_semanticos.iter().map(|(e, s)| e.com_sugestao(s.clone())));
    }

    if valido && !opcoes.sem_avisos {
        diagnosticos.extend(avisos::analisar(&leitura.programa));
    }

    diagnosticos.sort_by_key(|d| (d.pos.linha, d.pos.coluna));
    let (total_de_erros, _) = contar(&diagnosticos);
    if opcoes.json {
        print!("{}", json::para_json(caminho, VERSAO, &diagnosticos));
    } else {
        mostrar_texto(caminho, &codigo, &diagnosticos);
    }
    if total_de_erros > 0 {
        return 1;
    }

    if !opcoes.executar {
        if !opcoes.json {
            println!("{}: nenhum erro encontrado.", caminho);
        }
        return 0;
    }

    let mut runtime = Runtime::novo();
    if let Err(erro) = runtime.executar(&leitura.programa) {
        eprint!("{}", diagnostico::formatar(&erro, caminho, &codigo));
        return 1;
    }
    if detalhes {
        println!("\nPrograma executado com sucesso.");
    }
    0
}

fn mostrar_ajuda() {
    println!("NeoCOBOL {}", VERSAO);
    println!("Uso:");
    println!("  neocobol programa.neo          executa o programa");
    println!("  neocobol check programa.neo    verifica o programa sem executar");
    println!("Opções:");
    println!("  --detalhes           mostra as etapas (Lexer, Parser, Semântica)");
    println!("  --sem-avisos         não mostra os avisos (NEO4xxx)");
    println!("  --formato json       com check, mostra os diagnósticos em JSON");
    println!("  --versao             mostra a versão");
    println!("  --ajuda              mostra esta ajuda");
    println!("Códigos de saída: 0 (sucesso), 1 (erro no programa), 2 (opção inválida), 101 (falha interna).");
}

fn processar(argumentos: Vec<String>) -> i32 {
    let opcoes = match ler_opcoes(&argumentos) {
        Ok(opcoes) => opcoes,
        Err(mensagem) => {
            eprintln!("{}", mensagem);
            eprintln!("Use --ajuda para ver as opções.");
            return 2;
        }
    };

    if opcoes.versao {
        println!("NeoCOBOL {}", VERSAO);
        return 0;
    }
    if opcoes.ajuda {
        mostrar_ajuda();
        return 0;
    }
    if opcoes.json && opcoes.executar {
        eprintln!(
            "A opção --formato json só pode ser usada com check. Exemplo: neocobol check --formato json programa.neo"
        );
        return 2;
    }
    let caminho = match opcoes.arquivo.clone() {
        Some(caminho) => caminho,
        None => {
            if !opcoes.executar {
                eprintln!(
                    "O comando check precisa de um arquivo. Exemplo: neocobol check programa.neo"
                );
                return 2;
            }
            mostrar_ajuda();
            return 0;
        }
    };

    processar_arquivo(&caminho, &opcoes)
}

pub fn principal(argumentos: Vec<String>) -> i32 {
    let copia = argumentos.clone();
    let tentativa = std::thread::Builder::new()
        .stack_size(PILHA_DO_INTERPRETADOR)
        .spawn(move || processar(copia));
    match tentativa {
        Ok(thread) => thread.join().unwrap_or(101),
        Err(_) => processar(argumentos),
    }
}
