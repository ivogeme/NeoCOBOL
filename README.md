
# NeoCOBOL

Uma linguagem de programação experimental, inspirada na clareza do COBOL, feita do zero em Rust.

**Versão atual: 0.6.1.** Esta versão mostra vários erros de uma vez e avisos, e **quebra compatibilidade** com a 0.6.0. Veja o [CHANGELOG](CHANGELOG.md).

## O que é

O NeoCOBOL foi pensado para ser simples de ler e de aprender:

- Sintaxe pequena e clara
- Tipos explícitos, sem conversão automática
- Cálculos decimais exatos (`decimal`, usando `rust_decimal`)
- Erros e avisos com código, linha, coluna, trecho do código e ajuda, em português

Hoje a linguagem funciona por meio de um interpretador escrito em Rust, que roda inclusive no celular (Termux/Android). O projeto não busca reproduzir o COBOL original: a proposta é explorar uma linguagem moderna que preserve as ideias de legibilidade e de programas administrativos das linguagens clássicas.

## Início rápido

É preciso ter Rust e Cargo instalados.

~~~
git clone https://github.com/ivogeme/NeoCOBOL
cd NeoCOBOL
~~~

Crie um arquivo `ola.neo`:

~~~
display "Olá, mundo"
~~~

E execute:

~~~
cargo run -- ola.neo
~~~

### Comandos

~~~
neocobol programa.neo                       executa o programa
neocobol check programa.neo                 verifica o programa sem executar
neocobol --detalhes programa.neo            mostra também as etapas (Lexer, Parser, Semântica)
neocobol --sem-avisos programa.neo          não mostra os avisos
neocobol check --formato json programa.neo  mostra os diagnósticos em JSON
neocobol --versao
neocobol --ajuda
~~~

Por padrão o programa mostra só o resultado, os erros e os avisos. Com o Cargo, use `cargo run -- check programa.neo`. Depois de `cargo build --release`, o executável fica em `target/release/neocobol`. O código de saída é 0 (sucesso), 1 (erro no programa), 2 (opção inválida) ou 101 (falha interna).

## A linguagem

### Variáveis e tipos

~~~
decimal preco = 19.90
string nome = "Ana"
boolean ativo = true
~~~

Toda variável é declarada com tipo e valor inicial. Os tipos são `decimal`, `string` e `boolean`. O `vazio` é usado como tipo de retorno de funções que não devolvem valor. Não há conversão automática: `decimal x = "10"` é um erro. Comentários começam com `#`.

### Operadores

- Aritméticos: `+ - * / %` (o `+` também junta strings)
- Comparação: `== != > < >= <=`
- Lógicos: `and or not`
- Atribuição composta: `+= -= *= /= %=`

O `not` vale sobre a comparação inteira: `not x > 5` é o mesmo que `not (x > 5)`. O `and` e o `or` não calculam o lado direito quando o resultado já está decidido.

### Condicionais e repetição

~~~
decimal total = 100

if total >= 100
    display "Valor alto"
else
    display "Valor baixo"
end

decimal contador = 1
while contador <= 5
    display contador
    contador += 1
end
~~~

As condições precisam ser `boolean`.

### Funções

~~~
func dobro(numero: decimal) -> decimal
    return numero * 2
end

func saudar(nome: string) -> vazio
    display "Olá, {nome}!"
end

display dobro(10)
saudar("Ana")
~~~

- Parâmetros e retorno são tipados.
- Uma função enxerga apenas seus parâmetros, suas variáveis locais e as variáveis globais, nunca as variáveis locais de quem a chamou.
- Uma função com retorno precisa devolver valor em todos os caminhos.
- Chamar como instrução uma função que devolve valor gera o aviso NEO4003. Se a função só executa uma ação, declare-a com `-> vazio`.
- Funções só podem ser definidas no nível principal do programa.
- A recursão é limitada a 256 chamadas.

### Texto e interpolação

~~~
decimal preco = 250.75
decimal quantidade = 4
display "Total: {preco * quantidade}"
display "Ela disse \"oi\""
~~~

- O `{expressão}` é calculado quando o texto é criado e verificado antes da execução. Pode conter chamadas de função.
- Escapes disponíveis: `\"`, `\\`, `\n` e `\t`.
- `{}` vazio e `{` sem fechamento ficam como texto. Ainda não existe forma de escrever um `{x}` literal.

### Erros e avisos

Cada erro tem um código estável, o arquivo, a linha e a coluna, o trecho do código com um indicador e uma ajuda. O programa mostra todos os problemas que achar (até 20), em ordem de linha, e um resumo no fim quando há mais de um:

~~~
erro[NEO2101]: Variável não declarada
 --> erro1.neo:2:9
  |
2 | display totl
  |         ^^^^
  = A variável 'totl' não foi declarada. Declare-a antes de usá-la. ...
  = ajuda: Declare a variável antes de usá-la, por exemplo: decimal nome = 0
  = você quis dizer: total
~~~

Quando há um nome parecido, o programa sugere a correção ("você quis dizer"). Os avisos (NEO4xxx) mostram problemas que não impedem o programa de rodar: variável não utilizada, código inalcançável e valor devolvido e descartado. Eles não mudam o código de saída, e `--sem-avisos` os desliga. Para ferramentas de editor, `neocobol check --formato json programa.neo` mostra os diagnósticos em JSON.

Os erros e os avisos vão para a saída de erros. A tabela completa está em [ERROS.md](ERROS.md). As famílias são NEO1xxx (léxico e sintaxe), NEO2xxx (semântica e tipos), NEO3xxx (execução) e NEO4xxx (avisos).

## Arquitetura

~~~
Programa .neo
     ↓
Lexer → Tokens
     ↓
Parser → AST
     ↓
Análise semântica
     ↓
Avisos (opcional)
     ↓
Runtime → Execução
~~~

## Testes

- `cargo test` roda mais de 120 testes: os unitários (códigos, posições, avisos, JSON, sugestões e entradas inválidas), os da linha de comando (`tests/cli.rs`) e o dos programas completos (`tests/exemplos.rs`).
- A pasta `testes/` tem programas `.neo`. Para cada `nome.neo`, o arquivo `nome.saida` guarda a saída esperada e `nome.erro` guarda os erros e avisos esperados (um arquivo ausente conta como vazio). Os programas que começam com `erro_` devem terminar com código de saída 1.
- Para rodar um programa à mão: `cargo run -- testes/basico.neo`.

## Mudanças da 0.6.1 (quebram compatibilidade)

- Programas com vários problemas mostram todos (até 20), com um resumo no fim.
- Programas válidos podem mostrar avisos (NEO4xxx) na saída de erros. `--sem-avisos` os desliga.
- Erros de léxico e de sintaxe: só o primeiro de cada linha é mostrado, e os de sintaxe aparecem depois dos léxicos.

Detalhes no [CHANGELOG](CHANGELOG.md).

## Limitações atuais

- Não há biblioteca padrão, arrays nem registros.
- Não há entrada de dados pelo teclado nem leitura de arquivos.
- Só existe um tipo numérico (`decimal`).
- Só existe a repetição `while`, e não há `else if`.
- Não há módulos nem compilação para código nativo.
- Não existe forma de escrever um `{x}` literal em um texto.
- Um erro de execução ainda para o programa (só o primeiro é mostrado).
- Os avisos só aparecem quando o programa não tem erros.
- Uma instrução pode ter no máximo 1000 operadores, cerca de 50 níveis de parênteses e cerca de 150 blocos aninhados.
- O projeto ainda não tem a estabilidade de uma linguagem de produção.

## Próximos objetivos

O plano completo está em [ROADMAP.md](ROADMAP.md). Em resumo:

- Definir o idioma das palavras da linguagem
- Arredondamento e formatação de decimais e moeda
- Conversões explícitas de tipos, entrada de dados e arquivos
- Registros, arrays, `else if` e `for`
- Biblioteca padrão, módulos e pacotes

## Filosofia

O NeoCOBOL nasceu de uma observação: a ideia por trás do COBOL era muito boa, mas a linguagem envelheceu. Em vez de tentar reproduzi-la, este projeto a refaz do zero, como uma linguagem nova, mantendo a filosofia original e usando tecnologia moderna.

**O que o COBOL acertou e o NeoCOBOL quer preservar**

- **Legibilidade.** Um programa deve poder ser lido quase como um texto, inclusive por quem não é programador.
- **Dinheiro exato.** Cálculos decimais não podem esconder erros de arredondamento.
- **Dados organizados.** Informações de negócio (clientes, pedidos, notas) devem ser fáceis de representar e processar. *(planejado)*

**O que o NeoCOBOL faz de diferente**

- **Simples para quem está começando.** Sintaxe pequena, tipos explícitos e erros com código, linha, coluna e mensagem clara.
- **Tecnologia moderna.** Interpretador escrito em Rust, que já roda no celular (Termux).
- **Pequena de propósito.**

> Uma linguagem não precisa ser enorme para ser útil.

O projeto é experimental. As versões 0.x podem quebrar compatibilidade, e cada quebra é registrada no [CHANGELOG](CHANGELOG.md).

## Licença

NeoCOBOL é distribuído sob a licença Apache License 2.0. Consulte o arquivo [LICENSE](LICENSE).00 operadores; há limites de aproximadamente 50 níveis de parênteses ou chamadas aninhadas e 150 níveis de blocos.
- Não há arrays, registros, `for`, `else if`, biblioteca padrão, módulos ou acesso a arquivos pela própria linguagem.
- Ainda não existe compilação de programas NeoCOBOL para código nativo.

## Próximos objetivos

Os objetivos futuros podem mudar e não estão em ordem fixa:

- Definir a política de idioma das palavras-chave.
- Aprimorar arredondamento e formatação de decimais e valores monetários.
- Adicionar registros e outras estruturas de dados.
- Implementar entrada de dados e operações com arquivos.
- Explorar arrays, `else if` e `for`.
- Criar uma biblioteca padrão e um sistema de módulos.
- Ampliar as ferramentas de desenvolvimento, os testes e os diagnósticos.

## Filosofia

A NeoCOBOL nasceu da ideia de que a legibilidade do COBOL continua valiosa, mesmo que sua sintaxe e seu ecossistema pertençam a outra época. Em vez de reproduzir a linguagem original, o projeto constrói uma alternativa experimental com ferramentas modernas.

**O que preservar:**

- **Legibilidade:** programas fáceis de acompanhar, inclusive para iniciantes.
- **Cálculos decimais:** operações adequadas a valores que exigem representação decimal, respeitados os limites do tipo utilizado.
- **Dados organizados:** uma direção para versões futuras, especialmente em aplicações administrativas.

**O que fazer de diferente:**

- Uma sintaxe pequena, com tipos explícitos e mensagens de erro em português.
- Um interpretador em Rust que pode ser utilizado também no Android via Termux.
- Um projeto experimental que evolui em etapas, sem adicionar complexidade desnecessária.

> Uma linguagem não precisa ser enorme para ser útil.

As versões `0.x` podem introduzir mudanças incompatíveis. Essas alterações são documentadas no [CHANGELOG](CHANGELOG.md).

## Licença

A NeoCOBOL é distribuída sob a **Apache License 2.0**. Consulte o arquivo [LICENSE](LICENSE).
