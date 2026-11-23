import React, { useMemo } from 'react';
import { Item } from './Item.jsx';

const PAGE_SIZE = 20;

// Список с фильтром: комментарий с кириллицей и эмодзи 👋
export default function List({ items, query = '', onPick }) {
  const visible = useMemo(
    () => items.filter((item) => item.name.includes(query)).slice(0, PAGE_SIZE),
    [items, query],
  );
  const label = `Показано ${visible.length} из ${items.length}`;

  if (visible.length === 0) {
    return <p className="empty">Ничего не найдено</p>;
  }

  return (
    <div className="list" aria-label={label}>
      <ul onClick={(event) => onPick?.(event.target.dataset.id)}>
        {visible.map((item) => (
          <Item key={item.id} {...item} selected={item.id === 42} />
        ))}
      </ul>
      <footer>
        {label} <button type="button" disabled={!query}>Сбросить</button>
      </footer>
    </div>
  );
}
