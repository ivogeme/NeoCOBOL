
# Códigos de erro e avisos

Cada erro da NeoCOBOL tem um código estável: ele identifica o tipo de erro e não muda de significado entre versões (a partir da 0.6.0).

- NEO1xxx: erros léxicos e de sintaxe (o programa não pôde ser lido)
- NEO2xxx: erros semânticos e de tipos (o programa foi lido, mas tem um problema de significado)
- NEO3xxx: erros durante a execução
- NEO4xxx: avisos (o programa continua e roda normalmente)

## NEO1xxx: léxico e sintaxe

| Código | Erro | O que fazer |
| --- | --- | --- |
| NEO1001 | Caractere desconhecido | Remova o caractere ou coloque-o dentro de um texto entre aspas. |
| NEO1002 | String não terminada | Feche o texto com aspas duplas. |
| NEO1003 | Número decimal inválido | Use apenas um ponto decimal, por exemplo 12.50. |
| NEO1004 | Uso inválido de `!` | Para comparar diferença, use `!=`. |
| NEO1101 | Instrução inesperada | Uma instrução começa com um tipo (decimal, string ou boolean), um nome, display, if, while, func ou return. |
| NEO1102 | Expressão inesperada ou incompleta | Complete a expressão: falta um valor, uma variável ou uma chamada de função. |
| NEO1103 | Elemento esperado ausente | Confira se não falta algo, como `)` ou `end`. |
| NEO1104 | Tipo esperado | Use decimal, string ou boolean (ou vazio no retorno de função). |
| NEO1105 | Atribuição incompleta | Depois do nome, use `=` ou um operador como `+=`. |
| NEO1106 | Interpolação inválida | Confira a expressão entre chaves. |
| NEO1107 | Aninhamento ou tamanho excessivo | Divida a expressão ou o bloco em partes menores. Limites: cerca de 50 níveis de parênteses ou chamadas, cerca de 150 blocos, `not` ou `-` seguidos, e 1000 operadores por instrução. |
| NEO1108 | Fluxo de tokens vazio | Erro interno. Não deveria acontecer. |

## NEO2xxx: semântica e tipos

| Código | Erro | O que fazer |
| --- | --- | --- |
| NEO2001 | Tipos incompatíveis | Os dois lados da operação precisam ter tipos compatíveis. Não há conversão automática. |
| NEO2002 | Tipo incompatível em declaração ou atribuição | O valor precisa ter o mesmo tipo da variável. Não há conversão automática. |
| NEO2003 | Condição que não é boolean | A condição precisa resultar em true ou false, por exemplo `x > 0`. |
| NEO2004 | Tipo incorreto de argumento | Passe o argumento com o tipo declarado no parâmetro da função. |
| NEO2005 | Tipo de retorno incompatível | O valor devolvido precisa ter o tipo declarado depois de `->`. |
| NEO2006 | Valor vazio usado como valor | Uma função `vazio` não devolve valor. Use-a sozinha, como instrução (por exemplo `limpar()`), e não dentro de `display`, de uma conta, de uma comparação, de uma declaração, de um argumento ou de um texto com `{}`. |
| NEO2101 | Variável não declarada | Declare a variável antes de usá-la, por exemplo `decimal nome = 0`. Se houver um nome parecido, o programa sugere a correção. |
| NEO2102 | Função não encontrada | Confira o nome da função e se ela foi declarada com `func`. Se houver um nome parecido, o programa sugere a correção. |
| NEO2103 | Quantidade incorreta de argumentos | Confira quantos parâmetros a função declara. |
| NEO2104 | Declaração duplicada | Cada nome pode ser declarado uma única vez no mesmo escopo. A mensagem informa a linha da primeira declaração. |
| NEO2105 | `return` fora de função | O `return` só pode ser usado dentro de uma função. |
| NEO2106 | Retorno obrigatório ausente | Inclua um `return` em todos os caminhos da função. |
| NEO2107 | Função em local inválido | Declare funções apenas no nível principal do programa. |
| NEO2108 | Falha interna da análise | Erro interno. Não deveria acontecer. |

## NEO3xxx: execução

| Código | Erro | O que fazer |
| --- | --- | --- |
| NEO3001 | Divisão por zero | Confira se o divisor pode ser zero antes de dividir. |
| NEO3002 | Módulo por zero | Confira se o divisor pode ser zero antes de usar `%`. |
| NEO3003 | Overflow aritmético | O resultado ficou grande demais para o tipo decimal. |
| NEO3004 | Limite de chamadas excedido | Isso costuma indicar uma recursão sem condição de parada. |
| NEO3005 | Variável não encontrada na execução | Uma função usou uma variável global que ainda não tinha sido declarada quando foi chamada. Declare a variável global antes da primeira chamada da função. |
| NEO3006 | Função não encontrada na execução | Sem dica específica. |
| NEO3007 | Quantidade incorreta de argumentos (execução) | Sem dica específica. |
| NEO3008 | Retorno diferente do declarado | Sem dica específica. |
| NEO3009 | Arquivo não pode ser aberto | Confira o caminho e o nome do arquivo. |
| NEO3010 | Falha interna de execução | Erro interno. Não deveria acontecer. |

## NEO4xxx: avisos

| Código | Aviso | O que fazer |
| --- | --- | --- |
| NEO4001 | Variável não utilizada | Remova a variável ou use o valor dela. Atribuir um valor novo não conta como uso. |
| NEO4002 | Código inalcançável | Remova as instruções depois do `return` ou mova o `return` para o fim. |
| NEO4003 | Valor devolvido e descartado | Se a função só executa uma ação, declare-a com `-> vazio`. Se o valor importa, guarde-o numa variável. |