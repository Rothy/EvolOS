// Returns the printable label for a card rank.
function rankName(rank) {
  const names = ['', 'A', '2', '3', '4', '5', '6', '7', '8', '9', '10', 'J', 'Q', 'K'];
  return names[rank] || '';
}

// Returns the symbol for a suit index.
function suitSymbol(suit) {
  return ['♠', '♥', '♦', '♣'][suit];
}

// Builds a foundation destination without an object literal in a view calculation.
function foundationDest(f) {
  return {kind: 'foundation', f: f};
}

// Builds a tableau destination without an object literal in a view calculation.
function tableauDest(col) {
  return {kind: 'tableau', col: col};
}

// Builds a waste source for a drag calculation.
function wasteSource() {
  return {kind: 'waste'};
}

// Builds a foundation source for a drag calculation.
function foundationSource(f) {
  return {kind: 'foundation', f: f};
}

// Builds a tableau source for a drag calculation.
function tableauSource(col, at) {
  return {kind: 'tableau', col: col, at: at};
}

// Reports whether a suit has the red color.
function isRed(suit) {
  return suit === 1 || suit === 2;
}

// Returns a contrasting ink color for a card face.
function cardColor(suit) {
  return isRed(suit) ? '#b83a45' : '#17242a';
}

// Describes a card for status messages and hints.
function describeCard(card) {
  return rankName(card.rank) + ' ' + suitSymbol(card.suit);
}

// Counts all cards currently on the four foundations.
function foundationCount() {
  let count = 0;
  for (const pile of foundations) count += pile.length;
  return count;
}

// Computes the horizontal position of a tableau column.
function colX(col) {
  return 100 + col * 148;
}

// Computes a vertical compression factor for a long tableau column.
function columnScale(col) {
  const pile = tableau[col];
  let total = 0;
  for (let i = 0; i < pile.length - 1; i++) total += pile[i].up ? 34 : 18;
  return total > 310 ? 310 / total : 1;
}

// Computes a card position while keeping every column inside the board.
function tableauY(col, index) {
  const pile = tableau[col];
  const scale = columnScale(col);
  let y = 270;
  for (let i = 0; i < index; i++) y += (pile[i].up ? 34 : 18) * scale;
  return y;
}

// Shuffles a fresh deck and deals a new Klondike game.
function newGame() {
  const deck = [];
  for (let suit = 0; suit < 4; suit++) {
    for (let rank = 1; rank <= 13; rank++) {
      deck.push({id: suit * 13 + rank, rank: rank, suit: suit, up: false});
    }
  }
  for (let i = deck.length - 1; i > 0; i--) {
    const j = Math.floor(Math.random() * (i + 1));
    const temporary = deck[i];
    deck[i] = deck[j];
    deck[j] = temporary;
  }
  tableau = [[], [], [], [], [], [], []];
  foundations = [[], [], [], []];
  waste = [];
  let at = 0;
  for (let col = 0; col < 7; col++) {
    for (let row = 0; row <= col; row++) {
      const card = deck[at++];
      card.up = row === col;
      tableau[col].push(card);
    }
  }
  stock = deck.slice(at);
  for (const card of stock) card.up = false;
  moves = 0;
  selected = null;
  won = false;
  history = [];
  message = 'Viel Spaß! Ziehe Karten oder wähle erst die Quelle und dann das Ziel.';
}

// Checks that a tableau card and all cards below it form a movable sequence.
function validSequence(col, at) {
  const pile = tableau[col];
  if (!pile || at < 0 || at >= pile.length || !pile[at].up) return false;
  for (let i = at; i < pile.length - 1; i++) {
    const upper = pile[i];
    const lower = pile[i + 1];
    if (!lower.up || upper.rank !== lower.rank + 1) return false;
    if (isRed(upper.suit) === isRed(lower.suit)) return false;
  }
  return true;
}

// Returns the cards represented by a source without changing the game.
function sourceCards(source) {
  if (!source) return [];
  if (source.kind === 'waste') return waste.length ? [waste[waste.length - 1]] : [];
  if (source.kind === 'foundation') {
    const pile = foundations[source.f];
    return pile && pile.length ? [pile[pile.length - 1]] : [];
  }
  if (source.kind === 'tableau') {
    const pile = tableau[source.col];
    if (!pile || !validSequence(source.col, source.at)) return [];
    return pile.slice(source.at);
  }
  return [];
}

// Tests tableau building rules and suit-ordered foundation rules.
function canMove(source, dest) {
  const cards = sourceCards(source);
  if (!cards.length || !dest) return false;
  const card = cards[0];
  if (dest.kind === 'tableau') {
    if (source.kind === 'tableau' && source.col === dest.col) return false;
    const pile = tableau[dest.col];
    if (!pile) return false;
    if (!pile.length) return card.rank === 13;
    const target = pile[pile.length - 1];
    return target.up && target.rank === card.rank + 1 && isRed(target.suit) !== isRed(card.suit);
  }
  if (dest.kind === 'foundation') {
    if (cards.length !== 1 || card.suit !== dest.f) return false;
    if (source.kind === 'foundation' && source.f === dest.f) return false;
    return card.rank === foundations[dest.f].length + 1;
  }
  return false;
}

// Performs a legal move, flips an exposed card and records undo information.
function attemptMove(source, dest) {
  if (won || !canMove(source, dest)) return false;
  const record = {
    type: 'move',
    from: {kind: source.kind, col: source.col, at: source.at, f: source.f},
    to: {kind: dest.kind, col: dest.col, f: dest.f},
    count: sourceCards(source).length,
    flipped: null
  };
  let cards;
  if (source.kind === 'tableau') cards = tableau[source.col].splice(source.at);
  else if (source.kind === 'waste') cards = [waste.pop()];
  else cards = [foundations[source.f].pop()];
  if (dest.kind === 'tableau') tableau[dest.col].push(...cards);
  else foundations[dest.f].push(cards[0]);
  if (source.kind === 'tableau') {
    const pile = tableau[source.col];
    if (pile.length && !pile[pile.length - 1].up) {
      pile[pile.length - 1].up = true;
      record.flipped = pile[pile.length - 1].id;
    }
  }
  history.push(record);
  moves++;
  selected = null;
  won = foundationCount() === 52;
  message = won ? 'Gewonnen! Alle 52 Karten liegen im Ziel.' : describeCard(cards[0]) + ' gelegt.';
  return true;
}

// Draws one stock card or recycles the waste when the stock is empty.
function drawStock() {
  if (won) return;
  selected = null;
  if (stock.length) {
    const card = stock.pop();
    card.up = true;
    waste.push(card);
    history.push({type: 'draw'});
    moves++;
    message = 'Aufgedeckt: ' + describeCard(card) + '.';
  } else if (waste.length) {
    history.push({type: 'recycle'});
    stock = waste.slice().reverse();
    waste = [];
    for (const card of stock) card.up = false;
    moves++;
    message = 'Die Ablage wurde als neuer Vorrat bereitgelegt.';
  } else {
    message = 'Vorrat und Ablage sind leer.';
  }
}

// Reverses the latest draw, recycle or card move.
function undo() {
  const record = history.pop();
  if (!record) {
    message = 'Es gibt noch keinen Zug zum Rückgängigmachen.';
    return;
  }
  if (record.type === 'draw') {
    const card = waste.pop();
    if (card) {
      card.up = false;
      stock.push(card);
    }
  } else if (record.type === 'recycle') {
    waste = stock.slice().reverse();
    stock = [];
    for (const card of waste) card.up = true;
  } else if (record.type === 'move') {
    let cards = [];
    if (record.to.kind === 'tableau') {
      const pile = tableau[record.to.col];
      cards = pile.splice(pile.length - record.count, record.count);
    } else {
      cards = [foundations[record.to.f].pop()];
    }
    if (record.from.kind === 'tableau') {
      const pile = tableau[record.from.col];
      if (record.flipped !== null) {
        for (const card of pile) if (card.id === record.flipped) card.up = false;
      }
      pile.push(...cards);
    } else if (record.from.kind === 'waste') {
      cards[0].up = true;
      waste.push(cards[0]);
    } else {
      foundations[record.from.f].push(cards[0]);
    }
  }
  moves = Math.max(0, moves - 1);
  won = false;
  selected = null;
  message = 'Letzten Zug rückgängig gemacht.';
}

// Clears the current click-selection.
function clearSelection() {
  selected = null;
  message = 'Auswahl aufgehoben.';
}

// Reports whether a card belongs to the currently selected moving stack.
function isChosen(kind, col, index) {
  if (!selected || selected.kind !== kind) return false;
  if (kind === 'tableau') return selected.col === col && index >= selected.at;
  if (kind === 'foundation') return selected.f === col;
  return false;
}

// Handles a click on a tableau column background.
function clickColumn(col) {
  if (selected) {
    if (attemptMove(selected, {kind: 'tableau', col: col})) return;
    selected = null;
    message = 'Dieser Zug ist nicht möglich.';
  } else {
    message = 'Zuerst eine freie Karte oder einen Kartenstapel auswählen.';
  }
}

// Selects a tableau stack or tries the current selection on that column.
function clickTableau(col, at) {
  if (selected) {
    if (selected.kind === 'tableau' && selected.col === col && selected.at === at) {
      clearSelection();
      return;
    }
    if (attemptMove(selected, {kind: 'tableau', col: col})) return;
  }
  const card = tableau[col][at];
  if (card && card.up && validSequence(col, at)) {
    selected = {kind: 'tableau', col: col, at: at};
    message = describeCard(card) + ' ausgewählt.';
  } else {
    selected = null;
    message = 'Diese Karte ist nicht frei.';
  }
}

// Selects the top waste card or clears an existing waste selection.
function clickWaste() {
  if (selected && selected.kind === 'waste') {
    clearSelection();
    return;
  }
  if (waste.length) {
    selected = {kind: 'waste'};
    message = describeCard(waste[waste.length - 1]) + ' ausgewählt.';
  } else {
    selected = null;
    message = 'Die Ablage ist leer.';
  }
}

// Moves a selection to a foundation or selects that foundation’s top card.
function clickFoundation(f) {
  if (selected) {
    if (selected.kind === 'foundation' && selected.f === f) {
      clearSelection();
      return;
    }
    if (attemptMove(selected, {kind: 'foundation', f: f})) return;
  }
  const pile = foundations[f];
  if (pile.length) {
    selected = {kind: 'foundation', f: f};
    message = describeCard(pile[pile.length - 1]) + ' ausgewählt.';
  } else {
    selected = null;
    message = 'Dieses Zielfeld beginnt mit einem Ass der passenden Farbe.';
  }
}

// Handles a drop anywhere in a tableau column.
function dropTableau(dropped, col) {
  if (!dropped) return;
  if (!attemptMove(dropped, {kind: 'tableau', col: col})) message = 'Dieser Zug ist nicht möglich.';
}

// Handles a drop on a foundation.
function dropFoundation(dropped, f) {
  if (!dropped) return;
  if (!attemptMove(dropped, {kind: 'foundation', f: f})) message = 'Dieser Zug ist nicht möglich.';
}

// Finds and selects a useful legal move without changing the cards.
function hint() {
  if (won) {
    message = 'Die Runde ist bereits gewonnen.';
    return;
  }
  selected = null;
  const sources = [];
  if (waste.length) sources.push({kind: 'waste'});
  for (let col = 0; col < 7; col++) {
    for (let at = 0; at < tableau[col].length; at++) {
      if (tableau[col][at].up && validSequence(col, at)) sources.push({kind: 'tableau', col: col, at: at});
    }
  }
  for (const source of sources) {
    const cards = sourceCards(source);
    if (cards.length !== 1) continue;
    const card = cards[0];
    if (canMove(source, {kind: 'foundation', f: card.suit})) {
      selected = source;
      message = 'Tipp: ' + describeCard(card) + ' auf das passende Zielfeld legen.';
      return;
    }
  }
  let best = null;
  let bestScore = 0;
  for (const source of sources) {
    const cards = sourceCards(source);
    if (!cards.length) continue;
    for (let col = 0; col < 7; col++) {
      const dest = {kind: 'tableau', col: col};
      if (!canMove(source, dest)) continue;
      if (source.kind === 'tableau' && source.at === 0 && tableau[col].length === 0) continue;
      let score = 1;
      if (source.kind === 'waste') score = 3;
      if (source.kind === 'tableau' && source.at > 0 && !tableau[source.col][source.at - 1].up) score = 5;
      if (source.kind === 'tableau' && source.at > 0 && tableau[col].length === 0) score = Math.max(score, 4);
      if (score > bestScore) {
        bestScore = score;
        best = {source: source, dest: dest, card: cards[0]};
      }
    }
  }
  if (best) {
    selected = best.source;
    message = 'Tipp: ' + describeCard(best.card) + ' in Spalte ' + (best.dest.col + 1) + ' legen.';
  } else if (stock.length) {
    message = 'Tipp: Ziehe mit der Leertaste eine neue Vorratskarte.';
  } else if (waste.length) {
    message = 'Tipp: Klicke den leeren Vorrat an, um die Ablage wiederzuverwenden.';
  } else {
    message = 'Kein Zug gefunden. Mache einen Zug rückgängig oder beginne neu.';
  }
}
