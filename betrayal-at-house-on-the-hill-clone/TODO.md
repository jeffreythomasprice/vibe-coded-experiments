in flight:


todo:

1. Install the Package

Install git-lfs from the official Arch extra repository:
bash
sudo pacman -S git-lfs
Use code with caution.

2. Initialize Git LFS

Enable the global Git LFS smudge and clean filters for your user account (you only need to run this once per machine):
bash
git lfs install
Use code with caution.

3. Track Files in a Repository

Navigate to your repository directory and specify which file types or paths LFS should manage:
bash
git lfs track "*.psd"
Use code with caution.
This creates or updates a .gitattributes file. Stage and commit .gitattributes alongside your tracked files:
bash
git add .gitattributes
git commit -m "Track large files with Git LFS"



render individual rooms
randomly generate arrangements of doors, paths through the room
