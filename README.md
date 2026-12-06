# Arcana 3D

Editor 3D low poly com pintura em pixel art, escrito em Rust (egui + wgpu).
Modela com formas simples, junta as peças de forma limpa e pinta pixel a pixel
direto no modelo ou na textura. Também trabalha com tiles: você escolhe um
pedaço da textura e "carimba" quads no espaço 3D.

![Cena de exemplo](docs/exemplo.png)

## Rodar

```sh
cargo run --release
```

O executável fica em `target/release/arcana3d`.

Para instalar no menu de aplicativos (binário em `~/.local/bin`, ícone e
atalho `.desktop` em `~/.local/share`):

```sh
./install.sh
```

## O que dá para fazer

- **Formas**: cubo, plano, rampa, pirâmide, cilindro, cone, esfera, toro e escada
  (menu *Adicionar*, com tamanho e número de lados).
- **Edição de malha**: selecionar por objeto, face, aresta ou vértice; mover,
  girar e escalar com gizmo e encaixe na grade; extrudir faces e arestas, inset,
  subdividir, triangular, extrudir com escala na ponta (afinar ou alargar), dividir aresta, conectar vértices, criar face,
  mesclar vértices, inverter normais, espelhar, separar e duplicar.
- **Junções**: *Unir objetos* funde de verdade os sólidos que se tocam ou se
  atravessam (o que ficou por dentro some), solda as emendas, funde as faces
  vizinhas no mesmo plano e descarta vértices sobrando — levando a pintura
  junto. *Otimizar* faz essa limpeza em qualquer malha, *Espelhar cópia* cria a
  outra metade de um modelo e as booleanas (*União*, *Subtrair*, *Interseção*)
  continuam disponíveis à parte.
- **Tamanho do pixel travado**: ao esticar ou escalar, a face ganha pixels novos
  (na cor predominante dela) em vez de esticar a pintura; o padrão é definido em
  *Textura*, "Pixels por unidade" (16 px por unidade). Dá para desligar em
  "Manter tamanho do pixel".
- **Pixel art**: pincel, borracha (pixel transparente vira recorte), balde e
  conta-gotas, tanto no modelo 3D quanto no editor de textura. Shift+clique
  traça uma linha reta desde o último pixel (como no Aseprite), o espelho X/Y/Z
  pinta os dois lados do modelo ao mesmo tempo, e o painel de cor mostra uma
  rampa de sombras e luzes da cor escolhida, tons vizinhos e as últimas cores
  usadas. Cada face nova ganha um retângulo próprio no atlas, a textura cresce
  sozinha quando precisa e arte pintada à mão no atlas nunca é sobrescrita.
- **Tiles**: importe um tileset PNG (*Textura → Importar PNG*), arraste na
  textura para escolher o tile e clique no plano de trabalho para colocar quads,
  ou use *Tile na face* para aplicar o tile em faces existentes.
- **Arquivos**: projeto `.a3d` (malha + textura), exportação para OBJ + PNG e
  glTF binário (`.glb`, com filtro nearest e recorte por alfa), importação de OBJ.

## IA conectada (MCP)

O Arcana 3D tem um servidor [MCP](https://modelcontextprotocol.io) embutido, então
uma IA pode modelar e pintar direto no editor enquanto você assiste (tudo vai
para o histórico, Ctrl+Z desfaz). O servidor só aceita conexões deste
computador e fica em `http://127.0.0.1:7340/mcp`. Para trocar a porta, use
`ARCANA_MCP_PORT`.

- **Claude Code**: `claude mcp add arcana3d -- ~/.local/bin/arcana3d mcp`.
  O comando `arcana3d mcp` faz a ponte por stdio e abre o editor se ele
  estiver fechado.
- **Clientes com Streamable HTTP**: apontar para `http://127.0.0.1:7340/mcp`.
- **Arquivo de configuração**: `{"mcpServers": {"arcana3d": {"command": "arcana3d", "args": ["mcp"]}}}`.

Ferramentas disponíveis:

| Grupo | Ferramentas |
| --- | --- |
| Cena | `get_scene`, `new_scene` |
| Modelagem | `add_shape`, `create_mesh`, `transform`, `extrude` (com escala da ponta), `mesh_op`, `boolean`, `join`, `mirror_copy`, `object_op` |
| Pintura | `face_info`, `paint_faces`, `paint_pixels` (pixel art em linhas de texto com paleta) |
| Checagem e outros | `screenshot` (imagem do viewport), `settings`, `history`, `file` |

O mesmo servidor aparece em *Ajuda → Conectar uma IA (MCP)* e no indicador
"IA conectável" no canto da barra de menus.

## Temas e interface

Em *Ver → Tema* (ou no seletor no canto da barra de menus) há cinco temas
escuros: **Blender Escuro** (padrão), **Blender Grafite**, **Meia-noite**,
**Arcana** e **Floresta**. Em *Ver → Tamanho da interface* dá para ajustar a
escala. A interface tem faixa de ferramentas com ícones, painéis em cartões
recolhíveis e barras flutuantes no viewport. Tema, escala, velocidade do voo e
preferências ficam salvos em `~/.config/arcana3d/settings.json`.

## Atalhos

| Grupo | Teclas |
| --- | --- |
| Câmera | W A S D voa · Q / E desce / sobe · Shift devagar · botão direito olha em volta (e com a roda muda a velocidade) · Alt+direito orbita · meio (ou Shift+direito) arrasta a vista · roda dá zoom · F foca na seleção |
| Ferramentas | C selecionar · G mover · R girar · L escalar (ou Ctrl+1 a 4, como no Roblox Studio) · B pincel · O borracha · K balde · I conta-gotas · T tile · U tile na face |
| Seleção | 1 objeto · 2 face · 3 aresta · 4 vértice · Shift soma · arrastar = caixa · Ctrl+A tudo · Esc limpa |
| Mover | setas: um passo de grade · PgUp/PgDn sobe/desce · Ctrl+R gira 90° · Ctrl+T tomba 90° · Ctrl+D duplica |
| Malha | Ctrl+E extrudir · Ctrl+Shift+E extrudir e escalar · Ctrl+F criar face · M mesclar · J conectar · N inverter · P separar · Ctrl+J unir · Ctrl+M otimizar · Del apagar |
| Pintura | Shift+clique linha reta · Alt+clique captura a cor · X troca as cores · [ ] tamanho do pincel · , e . tom mais escuro / mais claro |
| Tiles | Z gira · V espelha · Tab troca o eixo do plano · PgUp/PgDn move o plano · Alt+clique leva o plano à face · Ctrl+clique apaga |
| Geral | Ctrl+Z desfazer · Ctrl+Shift+Z refazer · Ctrl+S salvar · Ctrl+O abrir · Ctrl+N novo |

## Desenvolvimento

```sh
cargo test --release  # malha, booleanas, UV, trava de pixel, união otimizada, pintura, arquivos
```

Para conferir a interface sem usar o mouse, o app aceita um roteiro por
variáveis de ambiente e salva uma captura de tela ao final:

```sh
ARCANA_SHOT=/tmp/tela.png ARCANA_SCRIPT="demo,tool:b" ./target/release/arcana3d
```

`ARCANA_SCRIPT` roda ações no início (`demo`, `add:cube`, `mode:face`,
`op:extrude`…) e `ARCANA_INPUT` injeta eventos, um por quadro
(`m:x,y` move o ponteiro, `d`/`u` aperta/solta, `k:G` tecla, `kd:W`/`ku:W`
segura/solta uma tecla, `mod:ctrl`, `s:op:join` roda uma ação do roteiro).

## Organização do código

| Arquivo | Conteúdo |
| --- | --- |
| `src/mesh.rs` | malha poligonal e operações (extrusão, solda, subdivisão…) |
| `src/csg.rs` | booleanas por árvore BSP, com UV preservada |
| `src/primitives.rs` | geradores das formas básicas |
| `src/texture.rs` | imagem do atlas, ferramentas de pintura, ocupação do atlas |
| `src/doc.rs` | documento, UV automática, trava de tamanho do pixel, otimização de malha, seleção e histórico |
| `src/color.rs` | rampa de sombra/luz e tons vizinhos |
| `src/io.rs` | projeto `.a3d`, OBJ e glTF |
| `src/render.rs` | renderizador wgpu (fora da tela, MSAA) |
| `src/viewport.rs` | viewport 3D: câmera, gizmos, pintura 3D, tiles |
| `src/texedit.rs` | editor 2D da textura |
| `src/app.rs`, `src/ops.rs` | janela, menus, painéis, atalhos e comandos |
| `src/theme.rs`, `src/ui.rs` | temas, preferências salvas, cartões e ícones da interface |
| `src/mcp.rs`, `src/tools.rs` | servidor MCP (HTTP e ponte stdio) e as ferramentas da IA |
