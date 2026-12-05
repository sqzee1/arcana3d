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
  subdividir, triangular, dividir aresta, conectar vértices, criar face,
  mesclar vértices, inverter normais, espelhar, separar e duplicar.
- **Junções**: *Unir objetos* solda os vértices da emenda e remove as faces que
  ficaram coladas por dentro; as booleanas (*União*, *Subtrair*, *Interseção*)
  resolvem peças que se atravessam e preservam a pintura.
- **Pixel art**: pincel, borracha (pixel transparente vira recorte), balde e
  conta-gotas, tanto no modelo 3D quanto no editor de textura. Cada face nova
  ganha um retângulo próprio no atlas com densidade de pixel uniforme
  (16 px por unidade por padrão), e a textura cresce sozinha quando precisa.
- **Tiles**: importe um tileset PNG (*Textura → Importar PNG*), arraste na
  textura para escolher o tile e clique no plano de trabalho para colocar quads,
  ou use *Tile na face* para aplicar o tile em faces existentes.
- **Arquivos**: projeto `.a3d` (malha + textura), exportação para OBJ + PNG e
  glTF binário (`.glb`, com filtro nearest e recorte por alfa), importação de OBJ.

## Atalhos

| Grupo | Teclas |
| --- | --- |
| Câmera | botão direito orbita · meio (ou Shift+direito) move a vista · roda dá zoom · Home enquadra |
| Ferramentas | Q selecionar · G mover · R girar · S escalar · B pincel · E borracha · K balde · I conta-gotas · T tile · U tile na face |
| Seleção | 1 objeto · 2 face · 3 aresta · 4 vértice · Shift soma · arrastar = caixa · Ctrl+A tudo · Esc limpa |
| Malha | Ctrl+E extrudir · F criar face · M mesclar · J conectar · N inverter · P separar · Ctrl+J unir · Del apagar · Ctrl+D duplicar |
| Pintura | Alt+clique captura a cor · X troca as cores · [ ] tamanho do pincel |
| Tiles | Z gira · V espelha · Tab troca o eixo do plano · PgUp/PgDn move o plano · Alt+clique leva o plano à face · Ctrl+clique apaga |
| Geral | Ctrl+Z desfazer · Ctrl+Shift+Z refazer · Ctrl+S salvar · Ctrl+O abrir · Ctrl+N novo |

## Desenvolvimento

```sh
cargo test            # malha, booleanas, UV automático, pintura, arquivos
```

Para conferir a interface sem usar o mouse, o app aceita um roteiro por
variáveis de ambiente e salva uma captura de tela ao final:

```sh
ARCANA_SHOT=/tmp/tela.png ARCANA_SCRIPT="demo,tool:b" ./target/release/arcana3d
```

`ARCANA_SCRIPT` roda ações no início (`demo`, `add:cube`, `mode:face`,
`op:extrude`…) e `ARCANA_INPUT` injeta eventos, um por quadro
(`m:x,y` move o ponteiro, `d`/`u` aperta/solta, `k:G` tecla, `mod:ctrl`).

## Organização do código

| Arquivo | Conteúdo |
| --- | --- |
| `src/mesh.rs` | malha poligonal e operações (extrusão, solda, subdivisão…) |
| `src/csg.rs` | booleanas por árvore BSP, com UV preservada |
| `src/primitives.rs` | geradores das formas básicas |
| `src/texture.rs` | imagem do atlas, ferramentas de pintura, ocupação do atlas |
| `src/doc.rs` | documento, UV automática, seleção e histórico |
| `src/io.rs` | projeto `.a3d`, OBJ e glTF |
| `src/render.rs` | renderizador wgpu (fora da tela, MSAA) |
| `src/viewport.rs` | viewport 3D: câmera, gizmos, pintura 3D, tiles |
| `src/texedit.rs` | editor 2D da textura |
| `src/app.rs`, `src/ops.rs` | janela, menus, painéis, atalhos e comandos |
