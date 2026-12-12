import { describe, expect, it } from 'vitest';
import './index.css';

describe('cover card button reset', () => {
  it('removes native button chrome from the shared cover card controls', () => {
    document.body.innerHTML = '<button class="media-card__meta" type="button">Album</button>';

    const card = document.querySelector<HTMLElement>('.media-card__meta');
    expect(card).not.toBeNull();
    expect(getComputedStyle(card!).backgroundColor).toBe('rgba(0, 0, 0, 0)');
    expect(getComputedStyle(card!).borderTopWidth).toBe('0px');
    expect(getComputedStyle(card!).paddingLeft).toBe('0px');
    expect(getComputedStyle(card!).width).toBe('100%');
  });
});
