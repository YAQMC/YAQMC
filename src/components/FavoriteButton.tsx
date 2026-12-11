import { Heart } from 'lucide-react';
import { useFavoriteAction } from '../application/favorite-action';
import type { Song } from '../domain/music';
import { IconButton } from './ui/IconButton';

interface FavoriteButtonProps {
  track: Song;
  size?: 'small' | 'medium' | 'large';
  iconSize?: number;
  className?: string;
  iconClassName?: string;
  /** 额外收紧可用性判定 (例如歌词页还要求有可播放的 numericId). */
  available?: boolean;
}

/**
 * 歌曲红心按钮. 状态、可写性与标签都来自 `useFavoriteAction`, 各页面只决定尺寸与位置.
 *
 * 点击不会冒泡到整行, 因此在「点行即播放」的列表里也不会误触发播放.
 */
export function FavoriteButton({
  track,
  size = 'small',
  iconSize = 15,
  className,
  iconClassName,
  available: availableOverride,
}: FavoriteButtonProps) {
  const { favorite, pending, available, label, toggle } = useFavoriteAction(track);
  return (
    <IconButton
      label={label}
      size={size}
      className={className}
      active={favorite}
      disabled={!(availableOverride ?? available) || pending}
      onClick={(event) => {
        event.stopPropagation();
        toggle();
      }}
    >
      <Heart className={iconClassName} size={iconSize} fill={favorite ? 'currentColor' : 'none'} />
    </IconButton>
  );
}
