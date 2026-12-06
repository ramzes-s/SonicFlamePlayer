export interface DropdownPlacement {
  left: number;
  width: number;
  maxHeight: number;
  openUpwards: boolean;
  top?: number;
  bottom?: number;
}

/**
 * Computes fixed viewport placement for a dropdown menu anchored to a trigger element
 * so it flips upward when space below is tight and never overflows window bounds.
 */
export function computeDropdownPlacement(
  anchorRect: DOMRect,
  width: number,
  preferredMaxHeight: number,
  estimatedContentHeight: number,
  viewportPadding = 10,
  gap = 4
): DropdownPlacement {
  const vw = window.innerWidth;
  const vh = window.innerHeight;

  const clampedWidth = Math.min(width, Math.max(160, vw - viewportPadding * 2));
  const left = Math.max(
    viewportPadding,
    Math.min(anchorRect.left, vw - clampedWidth - viewportPadding)
  );

  const spaceBelow = Math.max(0, vh - anchorRect.bottom - viewportPadding - gap);
  const spaceAbove = Math.max(0, anchorRect.top - viewportPadding - gap);
  const targetHeight = Math.min(preferredMaxHeight, Math.max(120, estimatedContentHeight));

  const openUpwards = spaceBelow < targetHeight && spaceAbove > spaceBelow;
  const available = openUpwards ? spaceAbove : spaceBelow;
  const maxHeight = Math.max(96, Math.min(preferredMaxHeight, available));

  if (openUpwards) {
    return {
      left,
      width: clampedWidth,
      maxHeight,
      openUpwards: true,
      bottom: vh - anchorRect.top + gap,
    };
  }

  return {
    left,
    width: clampedWidth,
    maxHeight,
    openUpwards: false,
    top: anchorRect.bottom + gap,
  };
}
