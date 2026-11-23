import React, { useEffect, useState } from 'react';
import type { ReactNode } from 'react';

interface CardProps<T> {
  title: string;
  items: readonly T[];
  count?: number;
  render: (item: T, index: number) => ReactNode;
}

enum Tone { Info = 'info', Warn = 'warn' }

const LIMIT = 10;

// Карточка со списком: комментарий с кириллицей и эмодзи 👋
export function Card<T extends { id: number }>({ title, items, count = 0, render }: CardProps<T>): JSX.Element {
  const [open, setOpen] = useState<boolean>(false);
  const tone: Tone = count > LIMIT ? Tone.Warn : Tone.Info;

  useEffect(() => {
    document.title = `${title} (${items.length})`;
  }, [title, items]);

  return (
    <section className="card" data-tone={tone} onClick={() => setOpen(!open)}>
      <Header title={title} badge={count as number} />
      {open && (
        <ul>
          {items.map((item, index) => (
            <li key={item.id}>{render(item, index)}</li>
          ))}
        </ul>
      )}
      <>Итого: {items.length} шт. 🙂</>
    </section>
  );
}

function Header({ title, badge }: { title: string; badge: number }) {
  return <h2 aria-label={title}>{title} <span>{badge}</span></h2>;
}
