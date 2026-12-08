// ================================================================
// Saída dos diagnósticos em JSON, para ferramentas de IDE.
// 0.6.1
// ================================================================

use crate::diagnostico::{Diagnostico, Severidade};

fn texto(s: &str) -> String {
    let mut saida = String::with_capacity(s.len() + 2);
    saida.push('"');
    for c in s.chars() {
        match c {
            '"' => saida.push_str("\\\""),
            '\\' => saida.push_str("\\\\"),
            '\n' => saida.push_str("\\n"),
            '\r' => saida.push_str("\\r"),
            '\t' => saida.push_str("\\t"),
            c if (c as u32) < 0x20 => saida.push_str(&format!("\\u{:04x}", c as u32)),
            c => saida.push(c),
        }
    }
    saida.push('"');
    saida
}

fn opcional(valor: &Option<String>) -> String {
    match valor {
        Some(s) => texto(s),
        None => "null".to_string(),
    }
}

fn um_diagnostico(d: &Diagnostico) -> String {
    let severidade = match d.severidade {
        Severidade::Erro => "erro",
        Severidade::Aviso => "aviso",
    };
    let ajuda = match d.ajuda {
        Some(a) => texto(a),
        None => "null".to_string(),
    };
    format!(
        "    {{ \"codigo\": {}, \"severidade\": {}, \"titulo\": {}, \"mensagem\": {}, \"linha\": {}, \"coluna\": {}, \"coluna_fim\": {}, \"esperado\": {}, \"recebido\": {}, \"ajuda\": {}, \"sugestao\": {} }}",
        texto(d.codigo),
        texto(severidade),
        texto(d.titulo),
        texto(&d.mensagem),
        d.pos.linha,
        d.pos.coluna,
        d.pos.fim,
        opcional(&d.esperado),
        opcional(&d.recebido),
        ajuda,
        opcional(&d.sugestao)
    )
}

// `coluna_fim` é exclusiva: é a coluna logo depois do último caractere do trecho.
pub fn para_json(arquivo: &str, versao: &str, diagnosticos: &[Diagnostico]) -> String {
    let erros = diagnosticos
        .iter()
        .filter(|d| d.severidade == Severidade::Erro)
        .count();
    let avisos = diagnosticos.len() - erros;
    let mut saida = String::new();
    saida.push_str("{\n");
    saida.push_str(&format!("  \"arquivo\": {},\n", texto(arquivo)));
    saida.push_str(&format!("  \"versao\": {},\n", texto(versao)));
    saida.push_str("  \"diagnosticos\": [");
    for (i, d) in diagnosticos.iter().enumerate() {
        saida.push_str(if i == 0 { "\n" } else { ",\n" });
        saida.push_str(&um_diagnostico(d));
    }
    if !diagnosticos.is_empty() {
        saida.push_str("\n  ");
    }
    saida.push_str("],\n");
    saida.push_str(&format!(
        "  \"resumo\": {{ \"erros\": {}, \"avisos\": {} }}\n",
        erros, avisos
    ));
    saida.push_str("}\n");
    saida
}
