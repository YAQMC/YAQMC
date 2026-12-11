import { ActionMenu } from './ui/ActionMenu';
import {
  songActionMenuItems,
  useSongActions,
  type SongActionsOptions,
} from '../application/song-actions';
import type { Song } from '../domain/music';

interface SongActionsMenuProps extends SongActionsOptions {
  track: Song;
  /** 触发按钮的无障碍名称, 如《歌名》的更多操作. */
  label: string;
  className?: string;
  size?: 'small' | 'medium' | 'large';
}

/** 行尾「三个点」按钮: 条目与右键菜单同源. */
export function SongActionsMenu({
  track,
  label,
  className,
  size = 'small',
  ...options
}: SongActionsMenuProps) {
  const { items, overlay } = useSongActions(track, options);
  return (
    <>
      <ActionMenu label={label} size={size} className={className}>
        {songActionMenuItems(items)}
      </ActionMenu>
      {overlay}
    </>
  );
}
