/** jsdom has no modal dialogs: a stand-in that only opens and closes one. */
export function standInForDialogs() {
  HTMLDialogElement.prototype.showModal = function () {
    this.setAttribute("open", "");
  };
  HTMLDialogElement.prototype.close = function () {
    this.removeAttribute("open");
  };
}
