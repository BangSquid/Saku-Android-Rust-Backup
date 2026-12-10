# OCR model attribution

Saku bundles the pre-trained `text-detection.rten` and `text-recognition.rten` models from the [Ocrs pre-trained models project](https://huggingface.co/robertknight/ocrs), maintained by Robert Knight for the [Ocrs OCR engine](https://github.com/robertknight/ocrs).

The model repository identifies its license as [Creative Commons Attribution-ShareAlike 4.0 International (CC BY-SA 4.0)](https://creativecommons.org/licenses/by-sa/4.0/). The models were trained on HierText and synthetic data; the upstream model documentation notes HierText's CC BY-SA 4.0 license. The model files are redistributed unchanged in `assets/ocr/`.

The OCR engine and bundled weights are provided for local receipt-text suggestions. OCR results can be incomplete or incorrect and are shown for user review before any transaction is saved.
