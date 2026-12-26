// Testes do comportamento da linha de comando, com o executável de verdade.

use std::path::PathBuf;
use std::process::{Command, Output};

fn executavel() -> &'static str {
    option_env!("CARGO_BIN_EXE_neocobol")
        .or(option_env!("CARGO_BIN_EXE_NeoCOBOL"))
        .expect("executável não encontrado")
}

fn rodar(argumentos: &[&str]) -> Output {
    Command::new(executavel())
        .args(argumentos)
        .current_dir(PathBuf::from(env!("CARGO_MANIFEST_DIR")))
        .output()
        .expect("não foi possível executar o programa")
}

fn saida(o: &Output) -> String {
    String::from_utf8_lossy(&o.stdout).to_string()
}

fn erros(o: &Output) -> String {
    String::from_utf8_lossy(&o.stderr).to_string()
}

#[test]
fn check_verifica_sem_executar() {
    let o = rodar(&["check", "testes/basico.neo"]);
    assert_eq!(o.status.code(), Some(0));
    assert_eq!(saida(&o), "testes/basico.neo: nenhum erro encontrado.\n");
    assert_eq!(erros(&o), "");
}

#[test]
fn check_mostra_erro_e_sai_com_1() {
    let o = rodar(&["check", "testes/erro_tipo.neo"]);
    assert_eq!(o.status.code(), Some(1));
    assert_eq!(saida(&o), "");
    assert!(erros(&o).contains("erro[NEO2001]"));
}

#[test]
fn execucao_normal_mostra_so_o_resultado() {
    let o = rodar(&["testes/basico.neo"]);
    assert_eq!(o.status.code(), Some(0));
    assert!(saida(&o).starts_with("59.70\n"));
    assert!(!saida(&o).contains("Lexer"));
    assert_eq!(erros(&o), "");
}

#[test]
fn detalhes_mostra_as_etapas() {
    let o = rodar(&["--detalhes", "testes/basico.neo"]);
    assert_eq!(o.status.code(), Some(0));
    let s = saida(&o);
    assert!(s.contains("NeoCOBOL 0.6.1.1"));
    assert!(s.contains("Compilando: testes/basico.neo"));
    assert!(s.contains("Lexer: "));
    assert!(s.contains("Parser: AST construída."));
    assert!(s.contains("Semântica: programa válido."));
    assert!(s.contains("59.70"));
    assert!(s.contains("Programa executado com sucesso."));
}

#[test]
fn detalhes_e_check_em_qualquer_ordem() {
    let combinacoes: [[&str; 3]; 3] = [
        ["--detalhes", "check", "testes/basico.neo"],
        ["check", "--detalhes", "testes/basico.neo"],
        ["check", "testes/basico.neo", "--detalhes"],
    ];
    for args in combinacoes.iter() {
        let o = rodar(args);
        assert_eq!(o.status.code(), Some(0), "args: {:?}", args);
        let s = saida(&o);
        assert!(s.contains("Lexer: "), "args: {:?}", args);
        assert!(s.contains("nenhum erro encontrado"), "args: {:?}", args);
        assert!(!s.contains("59.70"), "args: {:?}", args);
    }
}

#[test]
fn detalhes_com_erro_nao_mostra_sucesso() {
    let o = rodar(&["--detalhes", "testes/erro_tipo.neo"]);
    assert_eq!(o.status.code(), Some(1));
    let s = saida(&o);
    assert!(s.contains("Parser: AST construída."));
    assert!(!s.contains("Semântica: programa válido."));
    assert!(!s.contains("Programa executado com sucesso."));
    assert!(erros(&o).contains("erro[NEO2001]"));
}

#[test]
fn arquivo_inexistente_gera_neo3009() {
    let o = rodar(&["nao_existe.neo"]);
    assert_eq!(o.status.code(), Some(1));
    assert_eq!(saida(&o), "");
    assert!(erros(&o).contains("NEO3009"));
}

#[test]
fn opcao_desconhecida_sai_com_2() {
    let o = rodar(&["--xyz"]);
    assert_eq!(o.status.code(), Some(2));
    assert_eq!(saida(&o), "");
    assert!(erros(&o).contains("Opção desconhecida: --xyz"));
}

#[test]
fn argumento_extra_sai_com_2() {
    let o = rodar(&["a.neo", "b.neo"]);
    assert_eq!(o.status.code(), Some(2));
    assert!(erros(&o).contains("Argumento inesperado"));
}

#[test]
fn check_sem_arquivo_sai_com_2() {
    let o = rodar(&["check"]);
    assert_eq!(o.status.code(), Some(2));
    assert!(erros(&o).contains("check precisa de um arquivo"));
}

#[test]
fn versao_e_ajuda() {
    for arg in ["--versao", "-v"].iter() {
        let o = rodar(&[arg]);
        assert_eq!(o.status.code(), Some(0));
        assert_eq!(saida(&o), "NeoCOBOL 0.6.1.1\n");
    }
    let o = rodar(&["--ajuda"]);
    assert_eq!(o.status.code(), Some(0));
    assert!(saida(&o).contains("Uso:"));
    assert!(saida(&o).contains("check"));
    let o = rodar(&[]);
    assert_eq!(o.status.code(), Some(0));
    assert!(saida(&o).contains("Uso:"));
}

#[test]
fn erros_vao_para_stderr() {
    let o = rodar(&["testes/erro_divisao_por_zero.neo"]);
    assert_eq!(o.status.code(), Some(1));
    assert_eq!(saida(&o), "");
    assert!(erros(&o).contains("erro[NEO3001]"));
}

#[test]
fn avisos_nao_mudam_o_codigo_de_saida() {
    let o = rodar(&["testes/aviso_variavel_nao_usada.neo"]);
    assert_eq!(o.status.code(), Some(0));
    assert_eq!(saida(&o), "1\n");
    assert!(erros(&o).contains("aviso[NEO4001]"));
}

#[test]
fn sem_avisos_desliga_os_avisos() {
    let o = rodar(&["--sem-avisos", "testes/aviso_variavel_nao_usada.neo"]);
    assert_eq!(o.status.code(), Some(0));
    assert_eq!(saida(&o), "1\n");
    assert_eq!(erros(&o), "");
}

#[test]
fn check_mostra_avisos_e_sai_com_0() {
    let o = rodar(&["check", "testes/aviso_inalcancavel.neo"]);
    assert_eq!(o.status.code(), Some(0));
    assert_eq!(
        saida(&o),
        "testes/aviso_inalcancavel.neo: nenhum erro encontrado.\n"
    );
    assert!(erros(&o).contains("aviso[NEO4002]"));
}

#[test]
fn formato_json_no_check() {
    let o = rodar(&["check", "--formato", "json", "testes/erro_tipo.neo"]);
    assert_eq!(o.status.code(), Some(1));
    let s = saida(&o);
    assert!(s.contains("\"codigo\": \"NEO2001\""));
    assert!(s.contains("\"severidade\": \"erro\""));
    assert!(s.contains("\"resumo\": { \"erros\": 1, \"avisos\": 0 }"));
    assert_eq!(erros(&o), "");
}

#[test]
fn formato_json_sem_problemas() {
    let o = rodar(&["check", "--formato=json", "testes/basico.neo"]);
    assert_eq!(o.status.code(), Some(0));
    assert!(saida(&o).contains("\"diagnosticos\": [],"));
}

#[test]
fn formato_json_exige_check() {
    let o = rodar(&["--formato", "json", "testes/basico.neo"]);
    assert_eq!(o.status.code(), Some(2));
    assert!(erros(&o).contains("só pode ser usada com check"));
}

#[test]
fn formato_desconhecido_sai_com_2() {
    let o = rodar(&["check", "--formato", "xml", "testes/basico.neo"]);
    assert_eq!(o.status.code(), Some(2));
    assert!(erros(&o).contains("Formato desconhecido: xml"));
}

#[test]
fn mostra_no_maximo_20_erros_e_o_resumo() {
    let mut fonte = String::new();
    for i in 1..=25 {
        fonte.push_str(&format!("display v{}\n", i));
    }
    let caminho = std::env::temp_dir().join("neocobol_muitos_erros.neo");
    std::fs::write(&caminho, fonte).expect("não foi possível criar o arquivo");
    let o = rodar(&[caminho.to_str().expect("caminho")]);
    assert_eq!(o.status.code(), Some(1));
    let e = erros(&o);
    assert_eq!(e.matches("erro[NEO2101]").count(), 20);
    assert!(e.contains("e mais 5 diagnósticos não mostrados"));
    assert!(e.contains("25 erros."));
}

#[test]
fn json_com_varios_erros() {
    let o = rodar(&["check", "--formato", "json", "testes/erro_varios.neo"]);
    assert_eq!(o.status.code(), Some(1));
    let s = saida(&o);
    assert_eq!(s.matches("\"severidade\": \"erro\"").count(), 3);
    assert!(s.contains("\"resumo\": { \"erros\": 3, \"avisos\": 0 }"));
}

#[test]
fn json_inclui_a_sugestao() {
    let o = rodar(&["check", "--formato", "json", "testes/erro_sugestao.neo"]);
    assert_eq!(o.status.code(), Some(1));
    assert!(saida(&o).contains("\"sugestao\": \"total\""));
}

#[test]
fn json_com_erros_lexicos() {
    let o = rodar(&["check", "--formato", "json", "testes/erro_lexico_varios.neo"]);
    assert_eq!(o.status.code(), Some(1));
    let s = saida(&o);
    assert_eq!(s.matches("\"severidade\": \"erro\"").count(), 3);
    assert!(s.contains("\"resumo\": { \"erros\": 3, \"avisos\": 0 }"));
}

#[test]
fn erros_de_sintaxe_em_blocos_aparecem_juntos() {
    let o = rodar(&["check", "testes/erro_sintaxe_em_bloco.neo"]);
    assert_eq!(o.status.code(), Some(1));
    assert!(erros(&o).contains("2 erros."));
}
