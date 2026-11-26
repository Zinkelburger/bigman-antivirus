/**
 * A path that, when it does not fit, gives up its folders before its file name:
 * "/home/sam/Downl…/invoice.pdf.desktop". The full path is the tooltip.
 */
export function PathText({ path, className = "" }: { path: string; className?: string }) {
  const cut = path.lastIndexOf("/", path.length - 2);
  const folder = cut >= 0 ? path.slice(0, cut + 1) : "";
  const name = cut >= 0 ? path.slice(cut + 1) : path;
  return (
    <span title={path} className={`flex min-w-0 font-mono ${className}`}>
      {/* Never narrower than "/h…": a folder cut to nothing would read as a different path.
          The folder gives way first; the name keeps its full width up to what the folder's
          4ch leave, and past that ends in its own ellipsis, so it is never clipped mid-word
          into another name ("install-tool.s"). */}
      {folder && <span className="min-w-[4ch] truncate">{folder}</span>}
      <span className={`shrink-0 truncate ${folder ? "max-w-[calc(100%-4ch)]" : "max-w-full"}`}>{name}</span>
    </span>
  );
}
